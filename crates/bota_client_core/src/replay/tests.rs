use super::*;
use crate::ReplayStatus;
#[cfg(feature = "ui")]
use crate::Source;
use crate::session::tests::{test_match_info, view_at};
use bota_proto::{ReplayHeader, ReplayRecord, WorldView, encode_frame_to_vec};

fn match_start() -> ReplayRecord {
    ReplayRecord::Msg(ServerMsg::MatchStart {
        info: test_match_info(),
    })
}

fn snapshot_view(tick: u32) -> WorldView {
    let mut view = view_at(tick, Vec::new());
    view.viewer = None;
    view.players[0].unit = None;
    view
}

fn snapshot(tick: u32) -> ReplayRecord {
    ReplayRecord::Msg(ServerMsg::Snapshot {
        view: snapshot_view(tick),
    })
}

fn wire(records: impl IntoIterator<Item = ReplayRecord>) -> Vec<u8> {
    let header = ReplayRecord::Header(ReplayHeader::new(bota_core::WIRE_FINGERPRINT));
    std::iter::once(header)
        .chain(records)
        .flat_map(|record| encode_frame_to_vec(&record).unwrap())
        .collect()
}

#[test]
fn byte_backed_player_is_send_and_plays_on_a_headless_clock() {
    use std::io::ErrorKind;
    fn sendable_source(player: impl MatchSource + Send + 'static) -> Box<dyn MatchSource + Send> {
        Box::new(player)
    }

    let player = ReplayPlayer::from_bytes(wire([match_start(), snapshot(0), snapshot(1)]));
    let mut source = sendable_source(player);
    let mut out = Vec::new();
    assert_eq!(source.status(), SourceStatus::Replay(ReplayStatus::Loading));
    source.poll(Duration::ZERO, &mut out);
    assert_eq!(out.len(), 2);
    assert_eq!(
        source
            .send(&bota_proto::ClientMsg::Pong)
            .unwrap_err()
            .kind(),
        ErrorKind::Unsupported
    );
    source.playback().unwrap().set_paused(true);
    source.poll(Duration::from_secs(1), &mut out);
    assert_eq!(source.status(), SourceStatus::Replay(ReplayStatus::Paused));
    assert_eq!(out.len(), 2);
    source.playback().unwrap().advance_ticks(1);
    source.poll(Duration::ZERO, &mut out);
    assert_eq!(
        out.pop(),
        Some(ServerMsg::Snapshot {
            view: snapshot_view(1)
        })
    );
    assert_eq!(
        source.status(),
        SourceStatus::Replay(ReplayStatus::Finished)
    );
}

#[test]
fn a_seat_accepts_projected_snapshots_and_events_from_replay() {
    use crate::session::tests::unit_row;
    use crate::{ClientSession, MatchStatic, SessionOptions};
    use bota_proto::{HeroId, SlotId, Team, UnitKind};
    use bota_replay::project::TeamProjector;

    let info = test_match_info();
    let statics = MatchStatic::new(&info).expect("valid statics");
    let mut seat = ClientSession::seat(
        statics,
        SlotId(0),
        Some(HeroId::PUDGE),
        SessionOptions::default(),
    )
    .expect("seat session");
    let mut projector = TeamProjector::new(Team::Radiant);
    let _ = projector.project_record(&ReplayRecord::Msg(ServerMsg::MatchStart { info }));

    let hero = unit_row(1, UnitKind::Hero, 600);
    for tick in 1..=3 {
        let mut view = view_at(tick, vec![hero.clone()]);
        view.viewer = None;
        for message in [
            ServerMsg::Snapshot { view },
            ServerMsg::Events {
                tick,
                events: Vec::new(),
            },
        ] {
            let projected = projector
                .project_record(&ReplayRecord::Msg(message))
                .expect("projected message");
            seat.ingest(projected, &mut ())
                .expect("seat accepts projection");
        }
    }
    assert_eq!(seat.current().expect("current view").tick, 3);
    assert_eq!(
        projector
            .remapped_id(hero.id)
            .expect("remapped hero")
            .generation,
        0
    );
}

#[cfg(feature = "ui")]
fn tick_records(tick: u32) -> Vec<ReplayRecord> {
    use bota_proto::{EventKind, Order, SlotId, SlotOrder, Target, Team};

    vec![
        snapshot(tick),
        ReplayRecord::Msg(ServerMsg::Events {
            tick,
            events: vec![EventKind::StructureDestroyed {
                unit: bota_proto::EntityId {
                    idx: tick,
                    generation: 0,
                },
                team: Team::Dire,
                kind: bota_proto::UnitKind::Tower,
                lane: Some(1),
                tier: Some(1),
                ranged: None,
            }],
        }),
        ReplayRecord::Orders {
            tick,
            orders: vec![SlotOrder {
                slot: SlotId(0),
                unit: None,
                order: Order::Move {
                    target: Target::None,
                },
                queue: false,
            }],
        },
    ]
}

#[cfg(feature = "ui")]
#[test]
fn stepping_delivers_orders_to_the_app_in_the_same_batch_as_their_events() {
    use crate::App;

    let mut records = vec![match_start()];
    records.extend(tick_records(0));
    records.extend(tick_records(1));
    let player = ReplayPlayer::from_bytes(wire(records));
    let mut app = App::new(Source::Replay(Box::new(player)));
    for message in app.source.poll(0.0) {
        app.handle(message);
    }
    for message in app.source.poll(0.0) {
        app.handle(message);
    }
    let Source::Replay(player) = &mut app.source else {
        unreachable!()
    };
    player.paused = true;
    player.advance_ticks(1.0);

    for message in app.source.poll(60.0) {
        app.handle(message);
    }

    assert!(
        !app.lost,
        "{:?}",
        app.feed.iter().map(|l| l.kind.clone()).collect::<Vec<_>>()
    );
    assert_eq!(app.view().unwrap().tick, 1);
    assert_eq!(app.shown_orders.len(), 1);
    assert_eq!(app.shown_orders[0].tick, 1);
    assert_eq!(app.feed.len(), 2);
}

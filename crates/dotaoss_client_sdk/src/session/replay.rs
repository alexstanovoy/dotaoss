use crate::session::tests::{test_match_info, view_at};
use dotaoss_proto::{
    EntityId, FullRecord, ReplayHeader, ReplayRecord, ServerMsg, Tick, WorldView,
    encode_frame_to_vec, encode_replay_header,
};
use dotaoss_replay::reader::{ReplayPlayer, ReplayStatus};

fn match_start() -> ReplayRecord {
    ReplayRecord::Msg(ServerMsg::MatchStart {
        info: Box::new(test_match_info()),
    })
}

fn snapshot_view(tick: u32) -> WorldView {
    let mut view = view_at(tick, Vec::new());
    view.viewer = None;
    view.players[0].unit = None;
    view
}

fn snapshot(tick: u32) -> ReplayRecord {
    ReplayRecord::Msg(ServerMsg::Spectate(Box::new(FullRecord::new(
        Tick::new(tick),
        snapshot_view(tick),
        Vec::new(),
    ))))
}

fn wire(records: impl IntoIterator<Item = ReplayRecord>) -> Vec<u8> {
    let mut out = encode_replay_header(ReplayHeader::current(dotaoss_core::BUILD_ID)).to_vec();
    for record in records {
        out.extend(encode_frame_to_vec(&record).unwrap());
    }
    out
}

#[test]
fn a_reader_can_be_sent_to_a_worker_and_stops_at_the_requested_tick() {
    fn sendable<T: Send + 'static>(reader: T) -> T {
        reader
    }
    let mut player = sendable(ReplayPlayer::from_bytes(wire([
        match_start(),
        snapshot(0),
        snapshot(1),
    ])));
    assert_eq!(player.status(), ReplayStatus::Loading);
    assert_eq!(player.read_through(0), [match_start(), snapshot(0)]);
    assert!(player.read_through(0).is_empty());
    assert!(!player.finished());
    assert_eq!(player.read_through(1), [snapshot(1)]);
    assert_eq!(player.status(), ReplayStatus::Finished);
    assert!(player.read_through(u32::MAX).is_empty());
}

#[test]
fn a_seat_accepts_projected_snapshots_and_events_from_replay() {
    use crate::session::tests::unit_row;
    use crate::{ClientSession, MatchStatic, SessionOptions};
    use dotaoss_core::projection::SideProjector;
    use dotaoss_proto::{HeroId, SlotId, Team, UnitKind};

    let info = test_match_info();
    let statics = MatchStatic::new(&info).expect("valid statics");
    let mut seat = ClientSession::seat(
        statics,
        SlotId::of::<0>(),
        Some(HeroId::PUDGE),
        SessionOptions::default(),
    )
    .expect("seat session");
    let mut projector = SideProjector::for_replay(Team::Radiant);
    assert!(
        projector
            .project_record(&ReplayRecord::Msg(ServerMsg::MatchStart {
                info: Box::new(info),
            }))
            .is_some()
    );

    let hero = unit_row(1, UnitKind::Hero, 600);
    for tick in 1..=3 {
        let mut view = view_at(tick, vec![hero.clone()]);
        view.viewer = None;
        let message =
            ServerMsg::Spectate(Box::new(FullRecord::new(Tick::new(tick), view, Vec::new())));
        let projected = projector
            .project_record(&ReplayRecord::Msg(message))
            .expect("projected message");
        seat.ingest(projected, &mut ())
            .expect("seat accepts projection");
    }
    assert_eq!(seat.current().expect("current view").tick, Tick::new(3));
    assert_eq!(
        projector
            .remapped_id(hero.id)
            .expect("remapped hero")
            .generation(),
        0
    );
}

fn tick_records(tick: u32) -> Vec<ReplayRecord> {
    use dotaoss_proto::{
        EventKind, NavTarget, Order, QueueMode, RecordedOrder, SlotId, SlotOrder, Team,
    };

    vec![
        ReplayRecord::Msg(ServerMsg::Spectate(Box::new(FullRecord::new(
            Tick::new(tick),
            snapshot_view(tick),
            vec![EventKind::StructureDestroyed {
                unit: EntityId::side(tick),
                team: Team::Dire,
                kind: dotaoss_proto::UnitKind::Tower,
                lane: Some(1),
                tier: Some(1),
                ranged: None,
            }],
        )))),
        ReplayRecord::Orders {
            tick: Tick::new(tick),
            orders: vec![SlotOrder {
                slot: SlotId::of::<0>(),
                order: RecordedOrder::Unit {
                    unit: None,
                    order: Order::Move {
                        target: NavTarget::None,
                    },
                    queue: QueueMode::Now,
                },
            }],
        },
    ]
}

#[test]
fn a_consumers_step_delivers_the_orders_and_events_of_one_tick_together() {
    let mut records = vec![match_start()];
    records.extend(tick_records(0));
    records.extend(tick_records(1));
    let mut player = ReplayPlayer::from_bytes(wire(records));
    let mut seat = crate::Seat::watching(crate::SessionOptions::default());
    for message in player.read_messages_through(0) {
        seat.ingest(message, &mut ()).unwrap();
    }
    assert_eq!(seat.session().unwrap().current().unwrap().tick, Tick::ZERO);
    let batch = player.read_messages_through(1);
    assert!(matches!(&batch[..], [
        ServerMsg::Spectate(record),
        ServerMsg::Orders { tick, orders },
    ] if record.tick == Tick::new(1) && *tick == Tick::new(1) && record.events.len() == 1 && orders.len() == 1));
    for message in batch {
        seat.ingest(message, &mut ()).unwrap();
    }
    let session = seat.session().unwrap();
    assert_eq!(session.current().unwrap().tick, Tick::new(1));
    assert_eq!(session.recent_events().len(), 2);
}

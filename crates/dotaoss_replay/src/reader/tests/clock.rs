use std::io::Cursor;
use std::sync::atomic::Ordering;

use dotaoss_proto::{
    AbilityId, EntityId, EventKind, Fixed, MatchStats, Order, ReplayCamera, ReplayRecord,
    ServerMsg, SideFacts, SlotId, SlotOrder, Target, Team, Vec2,
};

use super::fixtures::{counted, match_start, message, snapshot, wire};
use crate::reader::{MAX_RECORDS_PER_POLL, ReplayPlayer};

fn started_player(rate: u16, ticks: u32) -> ReplayPlayer {
    let mut records = vec![match_start(rate)];
    records.extend((0..=ticks).map(snapshot));
    let mut player = ReplayPlayer::from_reader(Cursor::new(wire(&records)));
    assert_eq!(player.poll(60.0).len(), 2);
    assert!(
        player.poll(60.0).is_empty(),
        "first render time is not replay time"
    );
    player
}

#[test]
fn thirty_hz_clock_releases_exactly_one_snapshot_per_tick() {
    let mut player = started_player(30, 30);
    for tick in 1..=30 {
        assert_eq!(player.poll(1.0 / 30.0), vec![message(snapshot(tick))]);
    }
    assert!(player.finished());
}

#[test]
fn clock_uses_the_recorded_rate_and_zero_rate_falls_back_to_one() {
    for rate in [0, 1, 10, 60, 120] {
        let mut player = started_player(rate, 10);
        assert_eq!(
            player.poll(1.0 / f32::from(rate.max(1))),
            vec![message(snapshot(1))]
        );
    }
}

#[test]
fn fractional_frame_times_accumulate_without_releasing_future_snapshots() {
    let mut player = started_player(30, 4);
    for tick in 1..=4 {
        assert!(player.poll(1.0 / 60.0).is_empty());
        assert_eq!(player.poll(1.0 / 60.0), vec![message(snapshot(tick))]);
    }
}

#[test]
fn pause_freezes_elapsed_time_and_step_queues_one_tick_without_reading() {
    let (reader, bytes, calls) = counted(wire(&[snapshot(0), snapshot(1), snapshot(2)]), 1);
    let mut player = ReplayPlayer::from_reader(reader);
    player.poll(0.0);
    player.poll(0.0);
    player.paused = true;
    assert_eq!(player.status(), crate::reader::ReplayStatus::Paused);
    let before = (bytes.load(Ordering::Relaxed), calls.load(Ordering::Relaxed));
    for _ in 0..10 {
        assert!(player.poll(60.0).is_empty());
    }
    assert_eq!(
        player.bytes_read(),
        wire(&[snapshot(0), snapshot(1)]).len() as u64,
        "one record of lookahead and no more"
    );

    player.advance_ticks(1.0);

    assert_eq!(
        (bytes.load(Ordering::Relaxed), calls.load(Ordering::Relaxed)),
        before
    );
    assert_eq!(player.poll(60.0), vec![message(snapshot(1))]);
    assert!(player.poll(60.0).is_empty());
    player.paused = false;
    assert_eq!(player.poll(1.0 / 30.0), vec![message(snapshot(2))]);
}

#[test]
fn speed_changes_scale_elapsed_time_without_discarding_ticks() {
    let mut player = started_player(30, 20);
    player.speed = 0.25;
    for _ in 0..3 {
        assert!(player.poll(1.0 / 30.0).is_empty());
    }
    assert_eq!(player.poll(1.0 / 30.0), vec![message(snapshot(1))]);
    player.speed = 2.0;
    assert_eq!(
        player.poll(1.0 / 30.0),
        vec![message(snapshot(2)), message(snapshot(3))]
    );
    player.speed = 16.0;
    assert_eq!(
        player.poll(1.0 / 30.0),
        (4..=19)
            .map(|tick| message(snapshot(tick)))
            .collect::<Vec<_>>()
    );
}

#[test]
fn first_snapshot_anchors_a_nonzero_recording_start() {
    let mut player = ReplayPlayer::from_reader(Cursor::new(wire(&[snapshot(900), snapshot(901)])));
    assert_eq!(player.poll(60.0), vec![message(snapshot(900))]);
    assert!(player.poll(60.0).is_empty());
    assert_eq!(player.poll(1.0 / 30.0), vec![message(snapshot(901))]);
}

#[test]
fn a_camera_sample_waits_for_its_tick_and_only_changes_its_seat() {
    let camera = ReplayCamera::DotaEye {
        eye: Vec2::from_ints(8192, 7424),
        ground: Fixed::from_int(128),
        zoom: Fixed { raw: 32768 },
    };
    let records = [
        snapshot(0),
        snapshot(1),
        snapshot(2),
        ReplayRecord::Camera {
            tick: 2,
            slot: SlotId(0),
            view: camera,
        },
    ];
    let mut player = ReplayPlayer::from_bytes(wire(&records));
    player.poll(0.0);
    player.poll(0.0);
    player.poll(1.0 / 30.0);
    assert_eq!(player.camera(SlotId(0)), None);
    player.poll(1.0 / 30.0);
    assert_eq!(player.camera(SlotId(0)), Some(camera));
    assert_eq!(player.camera(SlotId(1)), None);
}

#[test]
fn a_camera_sample_for_an_out_of_range_seat_names_the_error() {
    let mut player = ReplayPlayer::from_bytes(wire(&[ReplayRecord::Camera {
        tick: 0,
        slot: SlotId(u8::MAX),
        view: ReplayCamera::DotaEye {
            eye: Vec2::ZERO,
            ground: Fixed::ZERO,
            zoom: Fixed::ONE,
        },
    }]));
    player.poll(0.0);
    assert_eq!(
        player.error().unwrap().to_string(),
        "replay camera at tick 0 names invalid seat 255"
    );
}

fn tick_records(tick: u32) -> Vec<ReplayRecord> {
    vec![
        snapshot(tick),
        ReplayRecord::Msg(ServerMsg::Events {
            tick,
            events: vec![EventKind::StructureDestroyed {
                unit: dotaoss_proto::EntityId {
                    idx: tick,
                    generation: 0,
                },
                team: Team::Dire,
                kind: dotaoss_proto::UnitKind::Tower,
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

#[test]
fn snapshots_events_orders_and_match_end_remain_in_file_order_across_batches() {
    let mut records = vec![match_start(30)];
    for tick in 0..100 {
        records.extend(tick_records(tick));
    }
    records.push(ReplayRecord::Msg(ServerMsg::MatchOver {
        winner: Team::Radiant,
        stats: MatchStats {
            duration: 99,
            slots: Vec::new(),
            leaves: Vec::new(),
        },
    }));
    let mut player = ReplayPlayer::from_reader(Cursor::new(wire(&records)));
    let mut received = player.poll(0.0);
    player.paused = true;
    player.advance_ticks(100.0);
    for _ in 0..records.len() {
        let batch = player.poll(0.0);
        assert!(batch.len() <= MAX_RECORDS_PER_POLL);
        received.extend(batch);
        if player.finished() {
            break;
        }
    }
    assert!(player.finished());
    assert!(player.error().is_none());
    assert_eq!(
        received,
        records.into_iter().map(message).collect::<Vec<_>>()
    );
}

#[test]
fn future_orders_block_following_events_until_their_tick() {
    let mut records = vec![snapshot(0)];
    let future = tick_records(2);
    records.extend_from_slice(&future[2..]);
    records.extend_from_slice(&future[1..2]);
    let mut player = ReplayPlayer::from_reader(Cursor::new(wire(&records)));
    player.poll(0.0);
    assert!(player.poll(60.0).is_empty());
    player.advance_ticks(1.0);
    assert!(player.poll(0.0).is_empty());
    player.advance_ticks(1.0);
    assert_eq!(
        player.poll(0.0),
        vec![message(future[2].clone()), message(future[1].clone())]
    );
}

#[test]
fn future_events_and_pause_changed_wait_for_their_tick() {
    let pause_msg = ReplayRecord::Msg(ServerMsg::PauseChanged {
        tick: 5,
        pause: dotaoss_proto::PauseView {
            paused_by: Some(SlotId(0)),
            resume_countdown_ticks: 0,
            unpause_locked_ticks: 0,
        },
    });
    let events_msg = ReplayRecord::Msg(ServerMsg::Events {
        tick: 5,
        events: Vec::new(),
    });
    let records = vec![
        match_start(30),
        snapshot(0),
        pause_msg.clone(),
        events_msg.clone(),
    ];
    let mut player = ReplayPlayer::from_reader(Cursor::new(wire(&records)));
    let initial = player.poll(0.0);
    assert_eq!(initial.len(), 2, "only MatchStart and snapshot(0)");
    assert!(
        player.poll(0.0).is_empty(),
        "future PauseChanged and Events at tick 5 must not drain at tick 0"
    );
    player.advance_ticks(4.0);
    assert!(player.poll(0.0).is_empty(), "tick 4 is still before tick 5");
    player.advance_ticks(1.0);
    assert_eq!(
        player.poll(0.0),
        vec![message(pause_msg), message(events_msg)]
    );
}

fn facts(tick: u32) -> SideFacts {
    let entity = |idx| EntityId { idx, generation: 1 };
    SideFacts {
        tick,
        images: vec![(entity(7), entity(3))],
        enemy_bars: vec![(entity(3), vec![AbilityId(780), AbilityId(781)])],
    }
}

#[test]
fn side_facts_play_out_just_before_their_snapshot_and_not_before_its_tick() {
    let records = vec![
        match_start(30),
        snapshot(0),
        ReplayRecord::SideFacts(facts(1)),
        snapshot(1),
        ReplayRecord::SideFacts(facts(2)),
        snapshot(2),
    ];
    let mut player = ReplayPlayer::from_reader(Cursor::new(wire(&records)));
    // A tick of 30 Hz rounded up to the nanosecond, so that a whole tick is never short.
    let tick = std::time::Duration::from_nanos(33_333_334);
    assert_eq!(
        player.poll_played(std::time::Duration::from_secs(60)),
        vec![match_start(30), snapshot(0)]
    );
    assert!(
        player
            .poll_played(std::time::Duration::from_secs(60))
            .is_empty()
    );
    assert!(
        player.poll_played(tick / 2).is_empty(),
        "half a tick is not yet tick 1"
    );
    assert_eq!(
        player.poll_played(tick / 2),
        vec![ReplayRecord::SideFacts(facts(1)), snapshot(1)]
    );
    assert_eq!(
        player.poll_played(tick),
        vec![ReplayRecord::SideFacts(facts(2)), snapshot(2)]
    );
    assert!(player.error().is_none());
}

#[test]
fn side_facts_are_left_out_of_the_messages_a_reader_without_use_for_them_polls() {
    let records = vec![
        match_start(30),
        snapshot(0),
        ReplayRecord::SideFacts(facts(1)),
        snapshot(1),
    ];
    let mut player = ReplayPlayer::from_reader(Cursor::new(wire(&records)));
    assert_eq!(player.poll(60.0).len(), 2);
    assert!(player.poll(60.0).is_empty());
    assert_eq!(player.poll(1.0 / 30.0), vec![message(snapshot(1))]);
}

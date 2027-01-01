//! The rules of a live stream, each with what it is there for.

use std::sync::Arc;

use crate::tools::{
    Came, Random, answer, at, joined, kind, poll, publisher, receive, subscriber, tell,
    try_receive, world,
};
use crate::world::{World, WorldCodec};
use dotaoss_delta_stream::varint::write_u64;
use dotaoss_delta_stream::{
    Codec, ControlFrame, Delta, FrameLimits, Listener, Packet, Publisher, PublisherConfig, Step,
    StreamError, Subscriber,
};

const ASK: fn(u64) -> ControlFrame = |have| ControlFrame::CatchUp {
    stream: 0,
    incarnation: 1,
    have,
};

/// A publisher that has told the ticks up to one.
fn running(last: u32) -> Publisher<WorldCodec> {
    let mut publisher = publisher(1);
    for tick in 0..=last {
        publisher.publish(tick, world(tick)).expect("it is told");
    }
    publisher
}

/// What a frame of each kind looks like, and every way to bend it, is in the tests of its module.
#[test]
fn numbers_flags_and_tails_that_no_writer_makes_are_refused() {
    let decode = ControlFrame::decode;
    assert_eq!(decode(&[7, 5]), Ok(ControlFrame::LossHint { ticks: 5 }));
    assert_eq!(decode(&[0x87, 5]), Err(StreamError::Reserved));
    assert_eq!(decode(&[7, 0x85, 0x80, 0x00]), Err(StreamError::Overlong));
    let mut seventy_bits = vec![5, 0, 0];
    seventy_bits.extend([0xFF; 9]);
    seventy_bits.push(0x7F);
    assert_eq!(decode(&seventy_bits), Err(StreamError::OutOfRange));
    assert_eq!(decode(&[7, 5, 0]), Err(StreamError::Trailing));
}

#[test]
fn a_late_snapshot_never_turns_time_back() {
    let mut publisher = running(10);
    let late = answer(&mut publisher, &ASK(0)).unwrap();
    for tick in 11..=50 {
        tell(&mut publisher, tick);
    }
    let mut subscriber = joined(&mut publisher, at(0));
    tell(&mut publisher, 51);
    let early = tell(&mut publisher, 52);
    assert_eq!(receive(&mut subscriber, at(33), &early).ticks(), []);
    let came = receive(&mut subscriber, at(66), &late);
    assert_eq!((came.ticks(), subscriber.have()), (vec![], 51));
}

/// The stream that is followed next may be behind.
#[test]
fn a_switch_to_a_stream_that_is_behind_shows_nothing_until_it_has_caught_up() {
    let mut ahead = running(50);
    let mut subscriber = joined(&mut ahead, at(0));
    let mut behind = Publisher::new(
        WorldCodec,
        1,
        std::num::NonZeroU32::MIN,
        PublisherConfig::default(),
    );
    behind.publish(47, world(47)).unwrap();
    subscriber.switch(1);
    let question = poll(&mut subscriber, at(33)).sent;
    let pair = answer(&mut behind, &question[0]).unwrap();
    assert_eq!(receive(&mut subscriber, at(66), &pair).ticks(), []);
    let mut ticks = Vec::new();
    for tick in 48..=52 {
        ticks.extend(receive(&mut subscriber, at(99), &tell(&mut behind, tick)).ticks());
    }
    assert_eq!(ticks, [50, 51, 52]);
}

#[test]
fn a_publisher_that_is_made_anew_is_followed_after_one_question() {
    let mut old = running(3_000);
    let mut subscriber = subscriber();
    receive(&mut subscriber, at(0), &tell(&mut old, 3_001));
    let mut new = publisher(2);
    new.publish(3_002, world(3_002)).unwrap();
    let (mut questions, mut shown) = (0, Vec::new());
    for tick in 3_003..3_303 {
        let now = at(u64::from(tick) * 33);
        let mut came = receive(&mut subscriber, now, &tell(&mut new, tick));
        for question in came.sent.drain(..) {
            questions += 1;
            if let Some(pair) = answer(&mut new, &question) {
                shown.extend(receive(&mut subscriber, now, &pair).ticks());
            }
        }
        shown.extend(came.ticks());
    }
    assert_eq!(questions, 1);
    assert_eq!(shown, (3_003..3_303).collect::<Vec<_>>());
}

/// The steps of two publishers have the same numbers.
#[test]
fn a_new_publisher_empties_what_waits_whichever_frame_it_sends_first() {
    for first in ["delta", "sync", "pair", "snapshot"] {
        let mut old = running(10);
        let mut subscriber = joined(&mut old, at(0));
        tell(&mut old, 11);
        // These wait, with the numbers 13 and 14.
        for tick in [12, 13] {
            assert_eq!(
                receive(&mut subscriber, at(1), &tell(&mut old, tick)).ticks(),
                []
            );
        }
        let mut new = publisher(2);
        for tick in 14..25 {
            new.publish(tick, world(tick)).unwrap();
        }
        let frame = match first {
            "delta" => tell(&mut new, 25),
            "pair" => new.catch_up(2, 0).unwrap().unwrap().to_vec(),
            "sync" => {
                let mut still = (*world(24)).clone();
                for tick in 25..40 {
                    still.tick = tick;
                    still.events.clear();
                    let told = new.publish(tick, Arc::new(still.clone())).unwrap();
                    if let Some(packet) =
                        told.plain.filter(|packet| kind(packet.bytes()).0 == "sync")
                    {
                        receive(&mut subscriber, at(2), packet.bytes());
                    }
                }
                Vec::new()
            }
            _ => whole_step(&mut new, 25),
        };
        if !frame.is_empty() {
            receive(&mut subscriber, at(2), &frame);
        }
        let have = subscriber.have();
        if have == 0 {
            let pair = new.catch_up(2, 0).unwrap().unwrap();
            receive(&mut subscriber, at(3), &pair);
        }
        // Were the old steps still there, they would now be taken for the next ones of the new publisher.
        for _ in 0..4 {
            let tick = 50 + new.seq() as u32;
            let came = receive(&mut subscriber, at(4), &tell(&mut new, tick));
            assert_eq!((came.ticks(), came.sent.len()), (vec![tick], 0), "{first}");
            assert_eq!(*came.shown[0].state, *world(tick), "{first}");
        }
        // And nothing that the old one still says is heard.
        assert_eq!(
            receive(&mut subscriber, at(5), &tell(&mut old, 300)).ticks(),
            []
        );
    }
}

/// A step that is too large, and so told as a whole state.
fn whole_step(publisher: &mut Publisher<WorldCodec>, tick: u32) -> Vec<u8> {
    let mut large = (*world(tick)).clone();
    large.blob = Random(1).bytes(70_000);
    let told = publisher
        .publish(tick, Arc::new(large))
        .expect("it is told");
    assert_eq!(told.plain, told.repeated);
    let Some(Packet::Stream(bytes)) = told.plain else {
        panic!("it must arrive: {told:?}");
    };
    assert_eq!(kind(&bytes).0, "snapshot");
    bytes.to_vec()
}

#[test]
fn swapped_neighbours_heal_without_a_question() {
    let mut publisher = running(0);
    let mut subscriber = joined(&mut publisher, at(0));
    let (first, second) = (tell(&mut publisher, 1), tell(&mut publisher, 2));
    let early = receive(&mut subscriber, at(33), &second);
    let late = receive(&mut subscriber, at(34), &first);
    assert_eq!((early.ticks(), late.ticks()), (vec![], vec![1, 2]));
    assert_eq!((early.sent, late.sent), (vec![], vec![]));
}

/// Three packets of grace, and half a second between two questions.
#[test]
fn a_gap_is_asked_for_after_three_packets_and_again_after_half_a_second() {
    let mut publisher = running(0);
    let mut subscriber = joined(&mut publisher, at(0));
    tell(&mut publisher, 1);
    let mut asked = Vec::new();
    for tick in 2..40 {
        let now = at(u64::from(tick) * 33);
        let came = receive(&mut subscriber, now, &tell(&mut publisher, tick));
        asked.extend(came.sent.iter().map(|question| (tick, *question)));
        asked.extend(
            poll(&mut subscriber, now)
                .sent
                .iter()
                .map(|question| (tick, *question)),
        );
    }
    assert_eq!(asked, [(5, ASK(1)), (21, ASK(1)), (37, ASK(1))]);
}

/// A gap with nothing behind it is not waited on for ever.
#[test]
fn a_gap_without_further_packets_is_asked_for_after_half_a_second() {
    let mut publisher = running(0);
    let mut subscriber = joined(&mut publisher, at(0));
    tell(&mut publisher, 1);
    receive(&mut subscriber, at(100), &tell(&mut publisher, 2));
    assert_eq!(poll(&mut subscriber, at(599)).sent, []);
    assert_eq!(poll(&mut subscriber, at(600)).sent, [ASK(1)]);
}

/// An event is only ever told in its step.
#[test]
fn a_gap_is_repaired_with_the_missing_steps_and_loses_no_event() {
    let mut publisher = running(10);
    let mut subscriber = joined(&mut publisher, at(0));
    for tick in 11..=138 {
        tell(&mut publisher, tick);
    }
    let repair = answer(&mut publisher, &ASK(11)).unwrap();
    assert_eq!(kind(&repair), ("bundle", 128));
    let came = receive(&mut subscriber, at(33), &repair);
    let events: Vec<u32> = came
        .shown
        .iter()
        .flat_map(|shown| shown.state.events.clone())
        .collect();
    assert_eq!(events, (11..=138).collect::<Vec<_>>());
    assert_eq!(
        answer(&mut publisher, &ASK(139)),
        None,
        "nothing is missing"
    );
}

/// What is not kept any more cannot be repaired.
#[test]
fn a_gap_longer_than_what_is_kept_is_closed_with_the_last_states() {
    let mut publisher = running(10);
    let mut subscriber = joined(&mut publisher, at(0));
    for tick in 11..=139 {
        tell(&mut publisher, tick);
    }
    let pair = answer(&mut publisher, &ASK(11)).unwrap();
    assert_eq!(kind(&pair).0, "pair");
    assert_eq!(receive(&mut subscriber, at(33), &pair).ticks(), [139]);
    // The two states are those that the next step is foretold from.
    let next = receive(&mut subscriber, at(66), &tell(&mut publisher, 140));
    assert_eq!(*next.shown[0].state, *world(140));
}

#[test]
fn a_snapshot_that_answers_an_older_question_does_not_jump_over_steps() {
    let mut publisher = running(10);
    let mut subscriber = joined(&mut publisher, at(0));
    let steps: Vec<_> = (11..=140).map(|tick| tell(&mut publisher, tick)).collect();
    let late = answer(&mut publisher, &ASK(11)).unwrap();
    assert_eq!(kind(&late).0, "pair");
    assert_eq!(receive(&mut subscriber, at(33), &steps[0]).ticks(), [11]);
    assert_eq!(
        receive(&mut subscriber, at(66), &late).ticks(),
        [],
        "it has moved on"
    );
    assert_eq!(receive(&mut subscriber, at(99), &steps[1]).ticks(), [12]);
}

/// A step of no time must not become the base of a prediction, which divides by it.
#[test]
fn steps_of_a_pause_change_the_state_and_foretell_nothing() {
    let mut publisher = running(10);
    let mut subscriber = joined(&mut publisher, at(0));
    for countdown in (1..=3).rev() {
        let mut paused = (*world(10)).clone();
        paused.events.clear();
        paused.countdown = countdown;
        let told = publisher.publish(10, Arc::new(paused.clone())).unwrap();
        let came = receive(&mut subscriber, at(33), told.plain.unwrap().bytes());
        assert_eq!((came.ticks(), &*came.shown[0].state), (vec![10], &paused));
    }
    // A listener that joins within the pause foretells from the same two states.
    let mut later = joined(&mut publisher, at(40));
    let next = tell(&mut publisher, 11);
    for subscriber in [&mut subscriber, &mut later] {
        assert_eq!(
            *receive(subscriber, at(66), &next).shown[0].state,
            *world(11)
        );
    }
    // The bodies walk on as they went before the pause, so most of them need no byte.
    let mut steady = running(10);
    assert_eq!(next.len(), tell(&mut steady, 11).len());
}

#[test]
fn a_step_over_the_limit_is_told_as_a_whole_state_that_waits_for_those_before_it() {
    let mut publisher = running(10);
    let mut subscriber = joined(&mut publisher, at(0));
    let before = tell(&mut publisher, 11);
    let whole = whole_step(&mut publisher, 12);
    assert_eq!(
        receive(&mut subscriber, at(33), &whole).ticks(),
        [],
        "tick 11 has events"
    );
    assert_eq!(receive(&mut subscriber, at(34), &before).ticks(), [11, 12]);
    let next = receive(&mut subscriber, at(66), &tell(&mut publisher, 13));
    assert_eq!(*next.shown[0].state, *world(13));
}

/// The whole state itself is lost with its stream.
#[test]
fn a_gap_across_a_whole_state_is_repaired_up_to_it_and_closed_from_there() {
    let mut publisher = running(10);
    let mut subscriber = joined(&mut publisher, at(0));
    tell(&mut publisher, 11);
    tell(&mut publisher, 12);
    whole_step(&mut publisher, 13);
    tell(&mut publisher, 14);
    let repair = answer(&mut publisher, &ASK(11)).unwrap();
    assert_eq!(kind(&repair), ("bundle", 2));
    assert_eq!(receive(&mut subscriber, at(33), &repair).ticks(), [11, 12]);
    let pair = answer(&mut publisher, &ASK(13)).unwrap();
    assert_eq!(kind(&pair).0, "pair");
    assert_eq!(receive(&mut subscriber, at(66), &pair).ticks(), [14]);
}

/// A codec whose steps, and if asked its states, come out wrong.
struct Wrong {
    snapshots: bool,
}

impl Codec for Wrong {
    type State = World;
    const TWO_STEP: bool = true;

    fn encode_snapshot(&self, state: &World, out: &mut Vec<u8>) -> Result<(), StreamError> {
        WorldCodec.encode_snapshot(state, out)
    }
    fn decode_snapshot(&self, bytes: &[u8]) -> Result<World, StreamError> {
        let mut world = WorldCodec.decode_snapshot(bytes)?;
        world.bodies[0].health += i32::from(self.snapshots);
        Ok(world)
    }
    fn encode_delta(
        &self,
        older: Option<&World>,
        previous: &World,
        next: &World,
        step: Step,
        out: &mut Vec<u8>,
    ) -> Result<Delta, StreamError> {
        WorldCodec.encode_delta(older, previous, next, step, out)
    }
    fn decode_delta(
        &self,
        older: Option<&World>,
        previous: &World,
        step: Step,
        bytes: &[u8],
    ) -> Result<World, StreamError> {
        let mut world = WorldCodec.decode_delta(older, previous, step, bytes)?;
        // The step of a pair, which has no state before it, comes out right.
        world.countdown += u32::from(step.before > 0);
        Ok(world)
    }
    fn advance(&self, state: &World, ticks: u32) -> World {
        WorldCodec.advance(state, ticks)
    }
}

#[test]
fn a_wrong_hash_asks_once_for_a_snapshot_and_a_second_one_is_the_end() {
    let mut publisher = running(10);
    let mut subscriber = Subscriber::new(Wrong { snapshots: false }, 0, FrameLimits::default());
    let mut actions = Vec::new();
    let pair = answer(&mut publisher, &ASK(0)).unwrap();
    subscriber.on_bytes(at(0), &pair, &mut actions).unwrap();
    for tick in 11..=89 {
        subscriber
            .on_bytes(at(1), &tell(&mut publisher, tick), &mut actions)
            .unwrap();
    }
    actions.clear();
    // Every 90 ticks a step has a hash.
    subscriber
        .on_bytes(at(2), &tell(&mut publisher, 90), &mut actions)
        .unwrap();
    let came = Came::from(std::mem::take(&mut actions));
    assert_eq!((came.ticks(), came.sent), (vec![], vec![ASK(0)]));
    let pair = answer(&mut publisher, &ASK(0)).unwrap();
    subscriber.on_bytes(at(3), &pair, &mut actions).unwrap();
    let came = Came::from(actions);
    assert_eq!((came.ticks(), came.sent), (vec![90], vec![]));

    let mut subscriber = Subscriber::new(Wrong { snapshots: true }, 0, FrameLimits::default());
    let mut actions = Vec::new();
    subscriber.on_bytes(at(0), &pair, &mut actions).unwrap();
    assert_eq!(Came::from(actions).sent, [ASK(0)]);
    let again = subscriber.on_bytes(at(500), &pair, &mut Vec::new());
    assert_eq!(again, Err(StreamError::CodecsDiffer));
    let later = subscriber.poll(at(5_000), &mut Vec::new());
    assert_eq!(later, Err(StreamError::CodecsDiffer), "it asks no more");
}

#[test]
fn a_loss_is_answered_with_repeats_for_thirty_seconds() {
    let mut listener = Listener::new(at(0));
    for harmless in [ASK(0), ControlFrame::LossHint { ticks: 0 }] {
        listener.hear(at(0), &harmless);
        assert!(!listener.wants_repeats(at(0)), "{harmless:?}");
    }
    for loss in [ASK(7), ControlFrame::LossHint { ticks: 1 }] {
        listener.hear(at(40_000), &loss);
        assert!(listener.wants_repeats(at(69_999)));
        assert!(!listener.wants_repeats(at(70_000)));
        listener = Listener::new(at(0));
    }
}

/// Each step travels three times, so two datagrams in a row may be lost.
#[test]
fn a_repeating_datagram_holds_the_two_steps_before_it_and_saves_what_was_lost() {
    let mut publisher = running(10);
    let mut subscriber = joined(&mut publisher, at(0));
    let mut saved = None;
    for tick in 11..=13 {
        saved = publisher.publish(tick, world(tick)).unwrap().repeated;
    }
    let Some(Packet::Datagram(saved)) = saved else {
        panic!("{saved:?}");
    };
    assert_eq!(kind(&saved), ("bundle", 3));
    let came = receive(&mut subscriber, at(33), &saved);
    assert_eq!((came.ticks(), came.sent), (vec![11, 12, 13], vec![]));
    // The next hint names the two that a repeat has saved, and the one after it none.
    let hint = |ticks| vec![ControlFrame::LossHint { ticks }];
    assert_eq!(poll(&mut subscriber, at(9_999)).sent, []);
    assert_eq!(poll(&mut subscriber, at(10_000)).sent, hint(2));
    assert_eq!(poll(&mut subscriber, at(20_000)).sent, hint(0));
}

/// A connection can outlive the page that opened it.
#[test]
fn a_listener_that_says_nothing_for_thirty_seconds_is_gone_and_a_hint_keeps_it() {
    let mut listener = Listener::new(at(0));
    assert!(!listener.is_gone(at(29_999)));
    assert!(listener.is_gone(at(30_000)));
    let mut publisher = running(10);
    let mut subscriber = joined(&mut publisher, at(0));
    // Time goes on in a pause, in which no tick does.
    for second in 0..300 {
        for frame in poll(&mut subscriber, at(second * 1_000)).sent {
            listener.hear(at(second * 1_000), &frame);
        }
        assert!(!listener.is_gone(at(second * 1_000)), "after {second} s");
    }
}

#[test]
fn a_stream_without_changes_says_so_and_time_goes_on() {
    let mut publisher = running(10);
    let mut subscriber = joined(&mut publisher, at(0));
    let mut shown = Vec::new();
    let mut still = (*world(10)).clone();
    for tick in 11..=200 {
        still.tick = tick;
        still.events.clear();
        if let Some(packet) = publisher
            .publish(tick, Arc::new(still.clone()))
            .unwrap()
            .plain
        {
            let came = receive(&mut subscriber, at(33), packet.bytes());
            for state in &came.shown {
                assert_eq!(state.state.tick, state.tick);
            }
            shown.extend(came.ticks());
        }
    }
    // Every half second, and when a hash is due.
    assert_eq!(
        shown,
        [25, 40, 55, 70, 85, 90, 105, 120, 135, 150, 165, 180, 195]
    );
}

/// A tab that slept for minutes comes back to steps that cannot be joined to what it has.
#[test]
fn a_step_far_ahead_asks_at_once_and_is_not_kept() {
    let mut publisher = running(10);
    let mut subscriber = joined(&mut publisher, at(0));
    for tick in 11..5_000 {
        publisher.publish(tick, world(tick)).unwrap();
    }
    let came = receive(&mut subscriber, at(33), &tell(&mut publisher, 5_000));
    assert_eq!(came.sent, [ASK(11)]);
    let pair = answer(&mut publisher, &ASK(11)).unwrap();
    assert_eq!(receive(&mut subscriber, at(66), &pair).ticks(), [5_000]);
}

#[test]
fn a_refused_frame_changes_nothing() {
    let mut publisher = running(10);
    let mut subscriber = joined(&mut publisher, at(0));
    let good = tell(&mut publisher, 11);
    for end in 0..good.len() {
        let mut bad = good[..end].to_vec();
        bad.splice(0..end.min(1), [0xFF]);
        assert!(try_receive(&mut subscriber, at(1), &bad).is_err());
    }
    let mut sideband = vec![8, 0, 1];
    write_u64(&mut sideband, 0);
    let refused = try_receive(&mut subscriber, at(1), &sideband).err();
    assert_eq!(
        refused,
        Some(StreamError::UnknownTag(8)),
        "logs alone have them"
    );
    // So does the word that ends a chunk without a state.
    let ending = [&[0x14, 0, 1, 0, 11][..], &[0; 8]].concat();
    let refused = try_receive(&mut subscriber, at(1), &ending).err();
    assert_eq!(refused, Some(StreamError::OutOfRange));
    assert_eq!(receive(&mut subscriber, at(2), &good).ticks(), [11]);
}

#[test]
fn time_that_goes_back_is_refused_and_changes_nothing() {
    let mut publisher = running(10);
    let mut subscriber = joined(&mut publisher, at(0));
    let refused = publisher.publish(9, world(9));
    assert_eq!(
        refused,
        Err(StreamError::TickWentBack { last: 10, next: 9 })
    );
    assert_eq!(
        receive(&mut subscriber, at(1), &tell(&mut publisher, 11)).ticks(),
        [11]
    );
}

#[cfg(feature = "log-write")]
#[test]
fn a_large_packed_snapshot_is_unpacked_over_several_calls() {
    let config = PublisherConfig {
        packed: true,
        ..PublisherConfig::default()
    };
    let mut publisher = Publisher::new(WorldCodec, 0, std::num::NonZeroU32::MIN, config);
    let mut large = (*world(1)).clone();
    large.blob = (0..1_500_000u32).map(|nth| (nth / 1_000) as u8).collect();
    publisher.publish(1, Arc::new(large.clone())).unwrap();
    let pair = answer(&mut publisher, &ASK(0)).unwrap();
    assert!(pair.len() < 100_000, "{} bytes", pair.len());
    let mut subscriber = subscriber();
    assert_eq!(receive(&mut subscriber, at(0), &pair).ticks(), []);
    let mut calls = 1;
    let shown = loop {
        calls += 1;
        let mut actions = Vec::new();
        let more = subscriber.poll(at(1), &mut actions).unwrap();
        let came = Came::from(actions);
        assert_eq!(more, came.shown.is_empty());
        if let Some(shown) = came.shown.into_iter().next() {
            break shown;
        }
    };
    assert_eq!(*shown.state, large);
    // Never more than 256 KiB in one call, and not much less, though the packer makes many small blocks.
    assert!((6..=24).contains(&calls), "{calls} calls");
}

#[cfg(feature = "log-write")]
#[test]
fn bytes_behind_a_packed_body_are_refused() {
    use dotaoss_delta_stream::Frame;

    let config = PublisherConfig {
        packed: true,
        ..PublisherConfig::default()
    };
    let mut publisher = Publisher::new(WorldCodec, 0, std::num::NonZeroU32::MIN, config);
    let mut large = (*world(1)).clone();
    large.blob = vec![7; 10_000];
    publisher.publish(1, Arc::new(large)).unwrap();
    let mut pair = answer(&mut publisher, &ASK(0)).unwrap().to_vec();
    let limits = FrameLimits::default();
    let mut unpacked = Vec::new();
    assert!(matches!(
        Frame::decode(&pair, &limits, &mut unpacked),
        Ok(Frame::SnapshotPair(_))
    ));
    pair.extend_from_slice(b"garbage after the frame");
    let refused = Frame::decode(&pair, &limits, &mut unpacked).err();
    assert_eq!(refused, Some(StreamError::Trailing));
    let refused = try_receive(&mut subscriber(), at(0), &pair).err();
    assert_eq!(refused, Some(StreamError::Trailing));
}

#[test]
fn a_packed_body_says_which_feature_it_needs_where_that_is_off() {
    use dotaoss_delta_stream::Frame;

    let refused = Frame::decode(&[0x42, 0], &FrameLimits::default(), &mut Vec::new()).err();
    let cause = if cfg!(feature = "log") {
        StreamError::Truncated
    } else {
        StreamError::Packed
    };
    assert_eq!(refused, Some(cause));
    assert_eq!(
        StreamError::Packed.to_string(),
        "a packed body needs the `log` feature"
    );
}

/// However a server answers, it does not make a subscriber repeat itself without end.
#[test]
fn the_same_question_is_never_asked_twice_within_half_a_second() {
    use dotaoss_delta_stream::{Frame, Origin, TickSync};

    let mut publisher = running(10);
    let pair = answer(&mut publisher, &ASK(0)).unwrap();
    let mut wrong = Vec::new();
    Frame::TickSync(TickSync {
        origin: Origin {
            stream: 0,
            incarnation: 1,
        },
        seq: publisher.seq(),
        tick: 10,
        hash: Some(1),
    })
    .encode(&mut wrong);
    let mut subscriber = subscriber();
    let mut asked = Vec::new();
    for now in (0..1_000).step_by(10) {
        asked.extend(poll(&mut subscriber, at(now)).sent);
        for frame in [&pair[..], &wrong] {
            asked.extend(receive(&mut subscriber, at(now), frame).sent);
        }
    }
    let first = ControlFrame::CatchUp {
        stream: 0,
        incarnation: 0,
        have: 0,
    };
    assert_eq!(asked, [first, ASK(0), ASK(0)]);
}

/// In a pause without a countdown neither the state nor the tick changes, and no later step shows that one was lost.
#[test]
fn a_step_lost_before_a_quiet_pause_is_asked_for_while_it_lasts() {
    let mut publisher = running(10);
    let mut subscriber = joined(&mut publisher, at(0));
    let paused = Arc::new(World {
        countdown: 99,
        events: Vec::new(),
        ..(*world(10)).clone()
    });
    let lost = publisher.publish(10, Arc::clone(&paused)).unwrap();
    assert!(lost.plain.is_some());
    let (mut told, mut asked) = (0, Vec::new());
    for frame in 1..=30 {
        let now = at(frame * 33);
        if let Some(packet) = publisher.publish(10, Arc::clone(&paused)).unwrap().plain {
            told += 1;
            assert_eq!(kind(packet.bytes()), ("sync", 0));
            let came = receive(&mut subscriber, now, packet.bytes());
            assert_eq!(came.ticks(), [], "nothing is new");
            asked.extend(came.sent);
        }
    }
    assert_eq!(told, 2, "every half second");
    assert_eq!(asked, [ASK(11)]);
    let repair = answer(&mut publisher, &ASK(11)).unwrap();
    let came = receive(&mut subscriber, at(1_000), &repair);
    assert_eq!(*came.shown[0].state, *paused);
}

/// Nobody has a state that was not told yet. Each such number would else be a question of its own, with an answer of its own.
#[test]
fn a_number_past_the_last_state_gets_the_answer_of_who_has_nothing() {
    let mut publisher = running(300);
    let whole = publisher.catch_up(1, 0).unwrap().unwrap();
    let seq = publisher.seq();
    assert_eq!(publisher.catch_up(1, seq), Ok(None));
    for have in [seq + 1, seq + 2, u64::MAX] {
        let again = publisher.catch_up(1, have).unwrap().unwrap();
        assert!(Arc::ptr_eq(&again, &whole), "{have} is answered anew");
    }
}

/// To ask takes a few bytes, and to answer may take a whole state.
#[test]
fn a_peer_that_floods_a_publisher_with_questions_is_answered_twice_a_second() {
    let mut publisher = running(300);
    let mut listener = Listener::new(at(0));
    let mut answers = Vec::new();
    for now in 0..3_000 {
        // No two in a row are the same, and for none of them the steps are kept.
        let question = ASK(1 + now % 100);
        let answer = publisher.answer(at(now), &mut listener, &question).unwrap();
        answers.extend(answer.map(|_| now));
    }
    assert_eq!(answers, [0, 1, 2, 3, 500, 1_000, 1_500, 2_000, 2_500]);
    // Who waits for as long as a subscriber does is always answered.
    for now in (3_000..60_000).step_by(500) {
        let answer = publisher.answer(at(now), &mut listener, &ASK(7));
        assert!(answer.unwrap().is_some(), "after {now} ms");
    }
    let mut other = Listener::new(at(60_000));
    let answer = publisher.answer(at(60_000), &mut other, &ASK(7));
    assert!(
        answer.unwrap().is_some(),
        "each has an allowance of its own"
    );
}

#[test]
fn a_publisher_hears_every_frame_and_answers_those_for_its_stream() {
    let mut publisher = running(10);
    let mut listener = Listener::new(at(0));
    let other = ControlFrame::CatchUp {
        stream: 1,
        incarnation: 1,
        have: 0,
    };
    for frame in [ControlFrame::LossHint { ticks: 2 }, other] {
        let answer = publisher.answer(at(20_000), &mut listener, &frame);
        assert_eq!(answer, Ok(None), "{frame:?}");
    }
    assert!(listener.wants_repeats(at(20_000)));
    assert!(!listener.is_gone(at(49_999)));
    let answer = publisher.answer(at(20_000), &mut listener, &ASK(0));
    assert_eq!(kind(&answer.unwrap().unwrap()), ("pair", 0));
}

/// Publishers whose whole states take several calls to unpack.
#[cfg(feature = "log-write")]
mod large {
    use super::*;

    fn publisher(stream: u16, incarnation: u32) -> Publisher<WorldCodec> {
        let config = PublisherConfig {
            packed: true,
            ..PublisherConfig::default()
        };
        let incarnation = std::num::NonZeroU32::new(incarnation).expect("not zero");
        Publisher::new(WorldCodec, stream, incarnation, config)
    }

    /// `kind` makes blobs differ, which then do not fit a step.
    fn large(tick: u32, kind: u8) -> Arc<World> {
        let mut large = (*world(tick)).clone();
        large.blob = (0..1_500_000u32)
            .map(|nth| (nth / 1_000) as u8 ^ kind)
            .collect();
        Arc::new(large)
    }

    /// What comes of calls up to the one that says that nothing is left to unpack.
    fn unpack(subscriber: &mut Subscriber<WorldCodec>, now: std::time::Duration) -> Came {
        let mut actions = Vec::new();
        for _ in 0..200 {
            if !subscriber.poll(now, &mut actions).expect("a good frame") {
                return actions.into();
            }
        }
        panic!("it does not end");
    }

    #[test]
    fn two_whole_states_in_a_row_are_both_shown_and_nothing_is_asked() {
        let mut publisher = publisher(0, 1);
        publisher.publish(5, world(5)).unwrap();
        let mut subscriber = joined(&mut publisher, at(0));
        let (mut ticks, mut asked) = (Vec::new(), Vec::new());
        for tick in 6..40 {
            let state = large(tick, tick.min(7) as u8);
            let told = publisher.publish(tick, state).unwrap().plain.unwrap();
            let now = at(u64::from(tick) * 33);
            // Two pictures are drawn in each tick.
            for came in [
                receive(&mut subscriber, now, told.bytes()),
                poll(&mut subscriber, now),
                poll(&mut subscriber, now + at(16)),
            ] {
                ticks.extend(came.ticks());
                asked.extend(came.sent);
            }
        }
        assert_eq!(ticks, Vec::from_iter(6..40));
        assert_eq!(asked, []);
    }

    #[test]
    fn a_late_frame_of_another_stream_does_not_take_the_place_of_the_answer() {
        let (mut old, mut new) = (publisher(0, 1), publisher(1, 1));
        for publisher in [&mut old, &mut new] {
            publisher.publish(3, large(3, 0)).unwrap();
        }
        let late = old.catch_up(0, 0).unwrap().unwrap();
        let wanted = new.catch_up(0, 0).unwrap().unwrap();
        for frames in [[&wanted, &late], [&late, &wanted]] {
            let mut subscriber = subscriber();
            subscriber.switch(1);
            poll(&mut subscriber, at(0));
            for frame in frames {
                let came = receive(&mut subscriber, at(1), frame);
                assert_eq!(came.ticks(), []);
            }
            assert_eq!(unpack(&mut subscriber, at(2)).ticks(), [3]);
            assert_eq!(subscriber.have(), new.seq());
        }
    }

    /// However many of them there are.
    #[test]
    fn what_is_unpacked_for_the_stream_that_is_left_is_given_up() {
        let (mut old, mut new) = (publisher(0, 1), publisher(1, 1));
        for publisher in [&mut old, &mut new] {
            publisher.publish(3, large(3, 0)).unwrap();
        }
        let left = old.catch_up(0, 0).unwrap().unwrap();
        let mut subscriber = subscriber();
        for _ in 0..10 {
            receive(&mut subscriber, at(0), &left);
        }
        subscriber.switch(1);
        receive(
            &mut subscriber,
            at(1),
            &new.catch_up(0, 0).unwrap().unwrap(),
        );
        assert_eq!(unpack(&mut subscriber, at(2)).ticks(), [3]);
        assert_eq!(subscriber.have(), new.seq());
    }

    /// The frames of a publisher that was started anew come in any order.
    #[test]
    fn the_first_step_of_a_newer_publisher_does_not_take_the_place_of_its_answer() {
        let mut first = running(10);
        let mut subscriber = joined(&mut first, at(0));
        let mut second = publisher(0, 2);
        second.publish(11, large(11, 0)).unwrap();
        let pair = second.catch_up(1, first.seq()).unwrap().unwrap();
        let step = second.publish(12, large(12, 0)).unwrap().plain.unwrap();
        assert_eq!(receive(&mut subscriber, at(33), &pair).ticks(), []);
        receive(&mut subscriber, at(34), step.bytes());
        assert_eq!(unpack(&mut subscriber, at(35)).ticks(), [11, 12]);
    }

    /// Faster than they can be unpacked. What is too much is as good as lost, and what is there already goes on.
    #[test]
    fn more_large_frames_than_can_wait_do_not_keep_the_first_ones_from_being_shown() {
        let mut publisher = publisher(0, 1);
        publisher.publish(0, world(0)).unwrap();
        let mut subscriber = joined(&mut publisher, at(0));
        for tick in 1..=20 {
            let told = publisher.publish(tick, large(tick, tick as u8)).unwrap();
            let came = receive(&mut subscriber, at(1), told.plain.unwrap().bytes());
            assert_eq!((came.ticks(), came.sent), (vec![], vec![]));
        }
        assert_eq!(unpack(&mut subscriber, at(2)).ticks(), [1, 2, 3, 4]);
        // The next word of the publisher shows what is missing.
        let told = publisher.publish(21, large(21, 20)).unwrap().plain.unwrap();
        let mut asked = receive(&mut subscriber, at(33), told.bytes()).sent;
        asked.extend(poll(&mut subscriber, at(600)).sent);
        assert_eq!(asked, [ASK(5)]);
        let pair = answer(&mut publisher, &asked[0]).unwrap();
        receive(&mut subscriber, at(601), &pair);
        assert_eq!(unpack(&mut subscriber, at(602)).ticks(), [21]);
    }

    /// A line that brings several times what can be unpacked. What is asked for must not be what is lost.
    #[test]
    fn large_states_that_come_too_fast_are_left_out_but_time_goes_on() {
        let mut publisher = publisher(0, 1);
        publisher.publish(0, world(0)).unwrap();
        let mut subscriber = joined(&mut publisher, at(0));
        let mut shown = vec![0];
        for tick in 1..=200 {
            let told = publisher.publish(tick, large(tick, tick as u8)).unwrap();
            let now = at(u64::from(tick) * 33);
            let first = receive(&mut subscriber, now, told.plain.unwrap().bytes());
            for came in [
                first,
                poll(&mut subscriber, now),
                poll(&mut subscriber, now + at(16)),
            ] {
                shown.extend(came.ticks());
                for question in came.sent {
                    let answer = answer(&mut publisher, &question).expect("something is missing");
                    shown.extend(receive(&mut subscriber, now, &answer).ticks());
                }
            }
        }
        let longest = shown.windows(2).map(|pair| pair[1] - pair[0]).max();
        assert!(longest < Some(90), "no state for three seconds: {shown:?}");
        assert!(shown.last() > Some(&110), "{shown:?}");
    }
}

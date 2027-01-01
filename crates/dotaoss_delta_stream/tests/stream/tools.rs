//! What the tests share beside the codec.

use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Duration;

use dotaoss_delta_stream::{
    Action, ControlFrame, Frame, FrameLimits, Publisher, PublisherConfig, Shown, StreamError,
    Subscriber,
};

use crate::world::{Body, World, WorldCodec};

/// Randomness that a seed repeats.
pub struct Random(pub u64);

impl Random {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^ (mixed >> 31)
    }

    pub fn below(&mut self, end: u64) -> u64 {
        self.next() % end
    }

    /// True in `of_10_000` of ten thousand cases.
    pub fn chance(&mut self, of_10_000: u64) -> bool {
        self.below(10_000) < of_10_000
    }

    pub fn bytes(&mut self, count: usize) -> Vec<u8> {
        (0..count).map(|_| self.next() as u8).collect()
    }
}

/// A world in which everything moves and every tick has an event.
pub fn world(tick: u32) -> Arc<World> {
    let bodies = (0..8i32).map(|nth| Body {
        x: tick as i32 * (nth + 1),
        y: (tick as i32).pow(2) % 1_000 * nth,
        health: 500 - tick as i32 % 7,
    });
    Arc::new(World {
        tick,
        bodies: bodies.collect(),
        countdown: 0,
        events: vec![tick],
        blob: Vec::new(),
    })
}

pub fn at(milliseconds: u64) -> Duration {
    Duration::from_millis(milliseconds)
}

pub fn publisher(incarnation: u32) -> Publisher<WorldCodec> {
    let incarnation = NonZeroU32::new(incarnation).expect("not zero");
    Publisher::new(WorldCodec, 0, incarnation, PublisherConfig::default())
}

pub fn subscriber() -> Subscriber<WorldCodec> {
    Subscriber::new(WorldCodec, 0, FrameLimits::default())
}

/// What came of a frame: the states that are shown and the questions that are asked.
#[derive(Debug, Default)]
pub struct Came {
    pub shown: Vec<Shown<World>>,
    pub sent: Vec<ControlFrame>,
}

impl Came {
    pub fn ticks(&self) -> Vec<u32> {
        self.shown.iter().map(|shown| shown.tick).collect()
    }
}

impl From<Vec<Action<World>>> for Came {
    fn from(actions: Vec<Action<World>>) -> Self {
        let mut came = Self::default();
        for action in actions {
            match action {
                Action::Show(shown) => came.shown.push(shown),
                Action::Send(frame) => came.sent.push(frame),
            }
        }
        came
    }
}

pub fn try_receive(
    subscriber: &mut Subscriber<WorldCodec>,
    now: Duration,
    bytes: &[u8],
) -> Result<Came, StreamError> {
    let mut actions = Vec::new();
    subscriber.on_bytes(now, bytes, &mut actions)?;
    Ok(actions.into())
}

pub fn receive(subscriber: &mut Subscriber<WorldCodec>, now: Duration, bytes: &[u8]) -> Came {
    try_receive(subscriber, now, bytes).expect("a good frame")
}

pub fn poll(subscriber: &mut Subscriber<WorldCodec>, now: Duration) -> Came {
    let mut actions = Vec::new();
    subscriber
        .poll(now, &mut actions)
        .expect("the codecs agree");
    actions.into()
}

/// The plain bytes of the next tick.
pub fn tell(publisher: &mut Publisher<WorldCodec>, tick: u32) -> Vec<u8> {
    let told = publisher.publish(tick, world(tick)).expect("it is told");
    told.plain.expect("it has changed").bytes().to_vec()
}

/// The answer to a question.
pub fn answer(publisher: &mut Publisher<WorldCodec>, question: &ControlFrame) -> Option<Arc<[u8]>> {
    let ControlFrame::CatchUp {
        incarnation, have, ..
    } = *question
    else {
        panic!("not a question: {question:?}");
    };
    publisher.catch_up(incarnation, have).expect("an answer")
}

/// A subscriber that has the last state of a publisher.
pub fn joined(publisher: &mut Publisher<WorldCodec>, now: Duration) -> Subscriber<WorldCodec> {
    let mut subscriber = subscriber();
    let question = poll(&mut subscriber, now).sent;
    let pair = answer(publisher, &question[0]).expect("there is a state");
    assert_eq!(receive(&mut subscriber, now, &pair).shown.len(), 1);
    subscriber
}

/// The kind of a frame, and how many steps it has.
pub fn kind(bytes: &[u8]) -> (&'static str, usize) {
    let mut unpacked = Vec::new();
    match Frame::decode(bytes, &FrameLimits::default(), &mut unpacked).expect("a good frame") {
        Frame::Snapshot(_) => ("snapshot", 0),
        Frame::Delta(..) => ("delta", 1),
        Frame::Bundle(bundle) => ("bundle", bundle.changes.len()),
        Frame::TickSync(_) => ("sync", 0),
        Frame::SnapshotPair(_) => ("pair", 0),
        Frame::Sideband(_) => ("sideband", 0),
    }
}

//! A publisher and a subscriber over a bad line, two thousand times. After every packet it is checked that what is shown is what was
//! told, that time does not go back, and that no event is missing that the publisher could still repair.

use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::ops::Bound;
use std::sync::Arc;

use crate::tools::{Random, at, kind};
use crate::world::{Body, World, WorldCodec};
use dotaoss_delta_stream::{
    Action, Codec as _, ControlFrame, Frame, FrameLimits, Listener, Packet, Publisher,
    PublisherConfig, Shown, Subscriber,
};

const RUNS: u64 = 2_000;
const BODIES: usize = 12;
/// A thirtieth of a second, the time between two ticks, in milliseconds.
const FRAME: u64 = 33;
/// How many steps a publisher keeps.
const KEPT: u64 = 128;

/// How bad the line is; chances are of ten thousand.
#[derive(Debug)]
struct Line {
    loss: u64,
    burst: u64,
    swap: u64,
    double: u64,
    /// In frames.
    delay: u64,
}

/// One publisher of a stream, and all that it told.
struct Side {
    publisher: Publisher<WorldCodec>,
    incarnation: u32,
    /// By number.
    truth: BTreeMap<u64, Truth>,
}

struct Truth {
    tick: u32,
    state: Arc<World>,
    /// Whether it was told as a whole state and not as a step, so that it is not kept to be told again.
    whole: bool,
}

impl Side {
    fn new(stream: u16, incarnation: u32, packed: bool) -> Self {
        let number = NonZeroU32::new(incarnation).expect("not zero");
        #[cfg(not(feature = "log-write"))]
        let (config, _) = (PublisherConfig::default(), packed);
        #[cfg(feature = "log-write")]
        let config = PublisherConfig {
            packed,
            ..PublisherConfig::default()
        };
        Self {
            publisher: Publisher::new(WorldCodec, stream, number, config),
            incarnation,
            truth: BTreeMap::new(),
        }
    }
}

struct Run {
    random: Random,
    line: Line,
    /// How many more packets a burst of losses takes.
    burst: u64,
    frame: u64,
    tick: u32,
    pause: u32,
    /// Whether nothing at all changes in this pause, not even a countdown.
    quiet: bool,
    worlds: [World; 2],
    sides: [Side; 2],
    packed: bool,
    subscriber: Subscriber<WorldCodec>,
    listener: Listener,
    /// What is on its way, by the frame in which it comes and the order in which it was sent.
    down: BTreeMap<(u64, u64), Arc<[u8]>>,
    up: BTreeMap<(u64, u64), ControlFrame>,
    sent: u64,
    /// The publisher and the number of the last state that was shown, and its tick.
    followed: (u16, u32, u64),
    shown: Option<u32>,
    found: Found,
}

/// What happened, to see that the runs meet what they are for.
#[derive(Clone, Copy, Debug, Default)]
struct Found {
    lost: u32,
    repairs: u32,
    jumps: u32,
    restarts: u32,
    switches: u32,
    pauses: u32,
    quiet_pauses: u32,
    quiet_ends: u32,
    wholes: u32,
    repeats: u32,
    events: u32,
}

impl Run {
    fn new(seed: u64) -> Self {
        let mut random = Random(seed);
        let line = Line {
            loss: random.below(1_500),
            burst: 1 + random.below(40),
            swap: random.below(1_500),
            double: random.below(1_000),
            delay: random.below(6),
        };
        let packed = random.chance(3_000);
        let start = World {
            bodies: vec![Body::default(); BODIES],
            ..World::default()
        };
        Self {
            random,
            line,
            burst: 0,
            frame: 0,
            tick: 0,
            pause: 0,
            quiet: false,
            worlds: [start.clone(), start],
            sides: [Side::new(0, 1, packed), Side::new(1, 1, packed)],
            packed,
            subscriber: Subscriber::new(WorldCodec, 0, FrameLimits::default()),
            listener: Listener::new(at(0)),
            down: BTreeMap::new(),
            up: BTreeMap::new(),
            sent: 0,
            followed: (0, 0, 0),
            shown: None,
            found: Found::default(),
        }
    }

    fn now(&self) -> std::time::Duration {
        at(self.frame * FRAME)
    }

    /// Lets a tick, or a frame of a pause, go by.
    fn move_worlds(&mut self) {
        if self.pause == 0 && self.random.chance(12) {
            self.pause = 90 + self.random.below(60) as u32;
            self.quiet = self.random.chance(5_000);
            self.found.pauses += 1;
            self.found.quiet_pauses += u32::from(self.quiet);
        }
        self.pause = self.pause.saturating_sub(1);
        self.tick += u32::from(self.pause == 0);
        let calm = self.random.chance(200);
        for world in &mut self.worlds {
            world.events.clear();
            world.countdown = match self.pause.div_ceil(30) {
                1.. if self.quiet => 9,
                countdown => countdown,
            };
            world.tick = self.tick;
            if self.pause > 0 || calm {
                continue;
            }
            for (nth, body) in world.bodies.iter_mut().enumerate() {
                if self.random.chance(300) {
                    body.health = self.random.below(1_000) as i32;
                }
                let turn = (self.tick / 50) as usize + nth;
                if turn % 3 > 0 {
                    body.x += turn as i32 % 7 - 3;
                    body.y -= turn as i32 % 5;
                }
            }
            if self.random.chance(2_000) {
                world.events.push(self.tick);
            }
            if self.random.chance(10) {
                let size = self.random.below(2) * 70_000 + 100;
                world.blob = self.random.bytes(size as usize);
            }
        }
    }

    fn publish(&mut self) {
        for stream in 0..2u16 {
            let side = &mut self.sides[usize::from(stream)];
            if self.random.chance(3) {
                *side = Side::new(stream, side.incarnation + 1, self.packed);
                self.found.restarts += 1;
            }
            let state = Arc::new(self.worlds[usize::from(stream)].clone());
            let told = side
                .publisher
                .publish(self.tick, Arc::clone(&state))
                .expect("it is told");
            let whole = told
                .plain
                .as_ref()
                .is_none_or(|packet| kind(packet.bytes()).0 == "snapshot");
            let tick = self.tick;
            let truth = || Truth { tick, state, whole };
            side.truth.entry(side.publisher.seq()).or_insert_with(truth);
            if stream != self.subscriber.stream() {
                continue;
            }
            let wants = self.listener.wants_repeats(self.now());
            self.found.repeats += u32::from(wants);
            match if wants { told.repeated } else { told.plain } {
                Some(Packet::Datagram(bytes)) => self.send_datagram(bytes),
                Some(Packet::Stream(bytes)) => {
                    self.found.wholes += u32::from(kind(&bytes).0 == "snapshot");
                    self.send_reliably(bytes);
                }
                None => {}
            }
        }
    }

    fn send_datagram(&mut self, bytes: Arc<[u8]>) {
        if self.random.chance(8) {
            // Nothing comes for so long that not every step is kept.
            self.burst = self.random.below(3 * KEPT);
        }
        if self.burst > 0 || self.random.chance(self.line.loss) {
            self.burst = match self.burst {
                0 => self.random.below(self.line.burst),
                left => left - 1,
            };
            self.found.lost += 1;
            return;
        }
        let late = if self.random.chance(self.line.swap) {
            1 + self.random.below(3)
        } else {
            0
        };
        let due = self.frame + self.line.delay + late;
        self.sent += 1;
        self.down.insert((due, self.sent), Arc::clone(&bytes));
        if self.random.chance(self.line.double) {
            self.sent += 1;
            self.down.insert((due + 2, self.sent), bytes);
        }
    }

    /// Each answer has a stream of its own: none waits for another, and a loss makes it late.
    fn send_reliably(&mut self, bytes: Arc<[u8]>) {
        self.sent += 1;
        let due = self.frame + self.reliable_delay();
        self.down.insert((due, self.sent), bytes);
    }

    fn reliable_delay(&mut self) -> u64 {
        let mut delay = self.line.delay;
        while self.random.chance(self.line.loss) {
            delay += 2 * self.line.delay + 1;
        }
        delay
    }

    fn receive(&mut self) {
        let now = self.now();
        let later = self.down.split_off(&(self.frame + 1, 0));
        for (_, bytes) in std::mem::replace(&mut self.down, later) {
            let mut actions = Vec::new();
            self.subscriber
                .on_bytes(now, &bytes, &mut actions)
                .expect("a good frame");
            let shown = self.act(&actions);
            self.check(&shown, &bytes);
        }
        loop {
            let mut actions = Vec::new();
            let more = self
                .subscriber
                .poll(now, &mut actions)
                .expect("the codecs agree");
            assert!(
                self.act(&actions).is_empty(),
                "no frame here takes more than one call"
            );
            if !more {
                break;
            }
        }
    }

    /// Sends what is to be sent; what is to be shown.
    fn act(&mut self, actions: &[Action<World>]) -> Vec<Shown<World>> {
        let mut shown = Vec::new();
        for action in actions {
            match action {
                Action::Show(state) => shown.push(state.clone()),
                Action::Send(frame) => {
                    self.sent += 1;
                    let due = self.frame + self.reliable_delay();
                    self.up.insert((due, self.sent), *frame);
                }
            }
        }
        shown
    }

    /// Holds what a frame made the subscriber show against what was told.
    fn check(&mut self, shown: &[Shown<World>], bytes: &[u8]) {
        for state in shown {
            assert!(
                self.shown <= Some(state.tick),
                "tick {} after {:?}",
                state.tick,
                self.shown
            );
        }
        let floor = self.shown;
        self.shown = shown.last().map(|state| state.tick).or(floor);
        let start = start_of(bytes);
        let (stream, incarnation, had) = self.followed;
        if start.stream != stream || start.incarnation < incarnation {
            assert!(shown.is_empty(), "it is not followed any more");
            return;
        }
        let had = if start.incarnation > incarnation {
            0
        } else {
            had
        };
        let have = self.subscriber.have();
        self.followed = (stream, start.incarnation, have);
        let side = &self.sides[usize::from(stream)];
        if have == 0 || start.incarnation < side.incarnation {
            // What an older publisher told is not kept here.
            return;
        }
        let from = match start.whole {
            Some((answers, seq)) if had == 0 || (answers == Some(had) && seq > had) => seq - 1,
            _ => had,
        };
        if had > 0 && from > had {
            let lost = &side.truth[&(had + 1)];
            assert!(
                lost.whole || from + 1 - had > KEPT,
                "{had} to {from} could be repaired"
            );
            self.found.jumps += 1;
        }
        // Every state after the last one, once, and its events with it, but for what another stream had shown already.
        let wanted: Vec<_> = side
            .truth
            .range((Bound::Excluded(from), Bound::Included(have)))
            .filter(|(_, truth)| Some(truth.tick) >= floor)
            .map(|(_, truth)| &truth.state)
            .collect();
        let mut got: Vec<_> = shown.iter().map(|shown| &shown.state).collect();
        if got.len() == wanted.len() + 1 {
            // The word that nothing has changed moves time alone.
            let last = got.pop().expect("one more");
            let truth = &side.truth[&have];
            assert_eq!(
                **last,
                WorldCodec.advance(&truth.state, last.tick - truth.tick)
            );
        }
        assert_eq!(got, wanted, "{had} to {have}, shown {floor:?}");
        self.found.events += got
            .iter()
            .map(|state| state.events.len() as u32)
            .sum::<u32>();
    }

    fn answer(&mut self) {
        let now = self.now();
        let later = self.up.split_off(&(self.frame + 1, 0));
        for (_, frame) in std::mem::replace(&mut self.up, later) {
            self.listener.hear(now, &frame);
            assert!(!self.listener.is_gone(now));
            let ControlFrame::CatchUp {
                stream,
                incarnation,
                have,
            } = frame
            else {
                continue;
            };
            let publisher = &mut self.sides[usize::from(stream)].publisher;
            if let Some(bytes) = publisher.catch_up(incarnation, have).expect("an answer") {
                self.found.repairs += u32::from(kind(&bytes).0 == "bundle");
                self.send_reliably(bytes);
            }
        }
        assert!(
            !self.listener.is_gone(now),
            "it says something every ten seconds"
        );
    }

    fn step(&mut self, live: bool) {
        self.frame += 1;
        if live {
            self.move_worlds();
            self.publish();
            if self.random.chance(8) {
                let other = 1 - self.subscriber.stream();
                self.subscriber.switch(other);
                // It starts anew there, even if it was there before.
                self.followed = (other, 0, 0);
                self.found.switches += 1;
            }
        } else {
            // The line is good again, and the worlds stand still: in the end both sides are the same. In a quiet pause nothing tells
            // the last steps again that were lost, and the time does not show it either.
            self.line.loss = 0;
            self.burst = 0;
            self.tick += u32::from(!self.quiet);
            for world in &mut self.worlds {
                world.events.clear();
                world.countdown = u32::from(self.quiet);
                world.tick = self.tick;
            }
            self.publish();
        }
        self.receive();
        self.answer();
    }

    fn play(mut self) -> Found {
        let live = 600 + self.random.below(600);
        for _ in 0..live {
            self.step(true);
        }
        self.quiet = self.random.chance(5_000);
        self.found.quiet_ends += u32::from(self.quiet);
        for _ in 0..90 {
            self.step(false);
        }
        let settled = |run: &Self| {
            let side = &run.sides[usize::from(run.subscriber.stream())];
            run.subscriber.have() == side.publisher.seq()
        };
        for _ in 0..600 {
            if settled(&self) && self.shown.is_some_and(|shown| self.tick - shown < 30) {
                break;
            }
            self.step(false);
        }
        assert!(
            settled(&self),
            "the two ends are not the same: {:?}",
            self.line
        );
        let side = &self.sides[usize::from(self.subscriber.stream())];
        let last = &side.truth[&side.publisher.seq()].state;
        let world = &self.worlds[usize::from(self.subscriber.stream())];
        assert_eq!(WorldCodec.advance(last, self.tick - last.tick), *world);
        self.found
    }
}

/// Who sent a frame, and where a whole state in it starts: the question that it answers and its number.
struct Start {
    stream: u16,
    incarnation: u32,
    whole: Option<(Option<u64>, u64)>,
}

fn start_of(bytes: &[u8]) -> Start {
    let mut unpacked = Vec::new();
    let (origin, whole) = match Frame::decode(bytes, &FrameLimits::default(), &mut unpacked) {
        Ok(Frame::Snapshot(frame)) => (frame.origin, Some((None, frame.seq))),
        Ok(Frame::SnapshotPair(frame)) => (frame.origin, Some((Some(frame.answers), frame.seq))),
        Ok(Frame::Delta(origin, _)) => (origin, None),
        Ok(Frame::Bundle(frame)) => (frame.origin, None),
        Ok(Frame::TickSync(frame)) => (frame.origin, None),
        other => panic!("{other:?}"),
    };
    Start {
        stream: origin.stream,
        incarnation: origin.incarnation,
        whole,
    }
}

/// The runs of one thread in eight; libtest runs them side by side.
fn runs(part: u64) {
    let mut all = Found::default();
    for seed in (part..RUNS).step_by(8) {
        let found = std::panic::catch_unwind(|| Run::new(seed).play())
            .unwrap_or_else(|_| panic!("seed {seed} fails, and does so again"));
        all.lost += found.lost;
        all.repairs += found.repairs;
        all.jumps += found.jumps;
        all.restarts += found.restarts;
        all.switches += found.switches;
        all.pauses += found.pauses;
        all.quiet_pauses += found.quiet_pauses;
        all.quiet_ends += found.quiet_ends;
        all.wholes += found.wholes;
        all.repeats += found.repeats;
        all.events += found.events;
    }
    println!("{all:?}");
    for met in [
        all.lost,
        all.repairs,
        all.jumps,
        all.restarts,
        all.switches,
        all.pauses,
        all.quiet_pauses,
        all.quiet_ends,
        all.wholes,
        all.repeats,
        all.events,
    ] {
        assert!(
            met > 50,
            "these runs hardly meet what they are for: {all:?}"
        );
    }
}

macro_rules! parts {
    ($($name:ident: $part:literal),*) => {
        $(#[test]
        fn $name() {
            runs($part);
        })*
    };
}

parts!(
    a_bad_line_loses_no_state_that_can_be_repaired_0: 0,
    a_bad_line_loses_no_state_that_can_be_repaired_1: 1,
    a_bad_line_loses_no_state_that_can_be_repaired_2: 2,
    a_bad_line_loses_no_state_that_can_be_repaired_3: 3,
    a_bad_line_loses_no_state_that_can_be_repaired_4: 4,
    a_bad_line_loses_no_state_that_can_be_repaired_5: 5,
    a_bad_line_loses_no_state_that_can_be_repaired_6: 6,
    a_bad_line_loses_no_state_that_can_be_repaired_7: 7
);

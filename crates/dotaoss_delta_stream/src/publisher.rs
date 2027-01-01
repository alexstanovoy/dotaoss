//! The sending side of a live stream. It tells each tick once for all who listen, and keeps the last steps for those who missed
//! some.

use std::collections::VecDeque;
use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Duration;

use crate::StreamError;
use crate::chain::{Steps, has_passed};
use crate::codec::{Codec, Delta, Step};
use crate::control::ControlFrame;
use crate::frame::{
    Frame, FrameLimits, MAX_BUNDLE_BYTES, MAX_BUNDLE_DELTAS, MAX_DATAGRAM_BYTES, Origin,
    SnapshotPair, write_bundle_head, write_entry,
};
use crate::subscriber::RETRY;

/// How often a [`Listener`] is answered: as often as a subscriber asks again that gets no answer.
const ANSWER_EVERY: Duration = RETRY;
/// How far it may be ahead of that: three questions more than one at a time.
const ANSWERS_AHEAD: Duration = Duration::from_millis(1_500);
/// More than any frame that makes sense.
const MAX_WIRE_BYTES: usize = 1 << 30;
/// How many steps before the last one a datagram repeats for a peer that loses some.
const REPEATS: usize = 2;
/// How long a loss makes a [`Listener`] worth repeating for.
const REPEAT_FOR: Duration = Duration::from_secs(30);
/// How long a [`Listener`] may say nothing. It is told in time and not in ticks, which stand still in a pause.
const SILENCE: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug)]
pub struct PublisherConfig {
    pub limits: FrameLimits,
    /// Whether to make datagrams that repeat the steps before them.
    pub redundancy: bool,
    /// Whether to pack larger bodies with Zstandard.
    #[cfg(feature = "log-write")]
    pub packed: bool,
}

impl Default for PublisherConfig {
    fn default() -> Self {
        Self {
            limits: FrameLimits::default(),
            redundancy: true,
            #[cfg(feature = "log-write")]
            packed: false,
        }
    }
}

/// Encoded bytes, and the way that they travel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Packet {
    /// It may be lost.
    Datagram(Arc<[u8]>),
    /// Too large for a datagram: it takes a reliable stream of its own.
    Stream(Arc<[u8]>),
}

impl Packet {
    pub fn bytes(&self) -> &[u8] {
        match self {
            Self::Datagram(bytes) | Self::Stream(bytes) => bytes,
        }
    }
}

/// How one tick is told. There is nothing to send when nothing has changed for a few ticks only.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Told {
    /// For whoever loses nothing.
    pub plain: Option<Packet>,
    /// For whoever does ([`Listener::wants_repeats`]): the same, with the steps before it as far as they fit.
    pub repeated: Option<Packet>,
}

/// The publisher of one stream.
pub struct Publisher<C: Codec> {
    steps: Steps<C>,
    config: PublisherConfig,
    /// The last steps, each as a bundle holds it.
    kept: VecDeque<Kept>,
    kept_bytes: usize,
    /// The last pair that was sent, and the question and the state that it is for.
    answer: Option<(u64, u64, Arc<[u8]>)>,
}

struct Kept {
    seq: u64,
    entry: Vec<u8>,
}

impl<C: Codec> Publisher<C> {
    /// Each publisher of a stream needs a higher `incarnation` than the one before it: by that a subscriber knows that the numbers
    /// of the steps begin anew.
    pub const fn new(
        codec: C,
        stream: u16,
        incarnation: NonZeroU32,
        config: PublisherConfig,
    ) -> Self {
        let incarnation = incarnation.get();
        let origin = Origin {
            stream,
            incarnation,
        };
        Self {
            steps: Steps::new(codec, origin, config.limits),
            config,
            kept: VecDeque::new(),
            kept_bytes: 0,
            answer: None,
        }
    }

    /// The number of the last state; zero before the first.
    pub fn seq(&self) -> u64 {
        self.steps.chain.as_ref().map_or(0, |chain| chain.seq)
    }

    /// Tells the state of a tick, which may be the last one again: in a pause the state changes and time does not. The first state
    /// is told to nobody, for whoever listens has to ask first.
    pub fn publish(&mut self, tick: u32, state: Arc<C::State>) -> Result<Told, StreamError> {
        let first = self.steps.chain.is_none();
        let Some(frame) = self.steps.next(tick, state)? else {
            return Ok(Told::default());
        };
        if first {
            return Ok(Told::default());
        }
        let mut wire = Vec::new();
        frame.encode(&mut wire);
        let whole = matches!(frame, Frame::Snapshot(_));
        let change = match &frame {
            Frame::Delta(_, change) => {
                let mut entry = Vec::new();
                write_entry(&mut entry, change);
                let seq = change.seq;
                Some(Kept { seq, entry })
            }
            _ => None,
        };
        // A whole state in place of a step must arrive, for nothing repeats it.
        let plain = if whole {
            Packet::Stream(self.finish(wire)?)
        } else {
            self.packet(wire)?
        };
        let repeated = match change {
            Some(change) => {
                self.keep(change);
                self.repeat()?
            }
            None => None,
        };
        Ok(Told {
            repeated: Some(repeated.unwrap_or_else(|| plain.clone())),
            plain: Some(plain),
        })
    }

    /// Takes in what a peer says, and answers it if it asks for this stream: with what [`Self::catch_up`] gives. To ask takes a few
    /// bytes and to answer can take a whole state, so each [`Listener`] has an allowance: four questions at once, and one more each
    /// half second. Whoever gets no answer has to ask again after that time, as a [`Subscriber`](crate::Subscriber) does.
    pub fn answer(
        &mut self,
        now: Duration,
        listener: &mut Listener,
        frame: &ControlFrame,
    ) -> Result<Option<Arc<[u8]>>, StreamError> {
        listener.hear(now, frame);
        match *frame {
            ControlFrame::CatchUp {
                stream,
                incarnation,
                have,
            } if stream == self.steps.origin.stream && listener.may_ask(now) => {
                self.catch_up(incarnation, have)
            }
            _ => Ok(None),
        }
    }

    /// Answers a [`ControlFrame::CatchUp`] with bytes that must go over a reliable stream: the steps that are missing, if they are
    /// all kept, and else the two last states. None if nothing is missing or there is nothing yet. It does so as often as it is
    /// called, and every time may take milliseconds: a peer is to be answered with [`Self::answer`].
    pub fn catch_up(
        &mut self,
        incarnation: u32,
        have: u64,
    ) -> Result<Option<Arc<[u8]>>, StreamError> {
        let seq = self.seq();
        // The numbers of another publisher say nothing here, and neither do those that come after the last one.
        let have = if incarnation == self.steps.origin.incarnation && have <= seq {
            have
        } else {
            0
        };
        if seq == 0 || have == seq {
            return Ok(None);
        }
        if let Some(repair) = self.repair(have) {
            return self.finish(repair).map(Some);
        }
        if let Some((question, state, bytes)) = &self.answer
            && (*question, *state) == (have, seq)
        {
            return Ok(Some(Arc::clone(bytes)));
        }
        let Some(pair) = self.pair(have)? else {
            return Ok(None);
        };
        let bytes = self.finish(pair)?;
        self.answer = Some((have, seq, Arc::clone(&bytes)));
        Ok(Some(bytes))
    }

    /// The kept steps after `have`. They end early where a whole state took the place of one: that came reliably, or is asked for
    /// next.
    fn repair(&self, have: u64) -> Option<Vec<u8>> {
        let missing = have.checked_add(1).filter(|_| have > 0)?;
        let from = self.kept.partition_point(|kept| kept.seq < missing);
        let run = run_of(self.kept.iter().skip(from), missing, |seq| {
            seq.checked_add(1)
        });
        (run > 0).then(|| self.bundle(from, run))
    }

    /// `count` kept steps from the one at `from` on.
    fn bundle(&self, from: usize, count: usize) -> Vec<u8> {
        let mut wire = Vec::new();
        write_bundle_head(&mut wire, self.steps.origin, count);
        for kept in self.kept.iter().skip(from).take(count) {
            wire.extend_from_slice(&kept.entry);
        }
        wire
    }

    /// The last step behind as many of those before it as a datagram holds.
    fn repeat(&self) -> Result<Option<Packet>, StreamError> {
        if !self.config.redundancy {
            return Ok(None);
        }
        // Steps in a row alone: none from before a whole state.
        let newest = self.kept.iter().rev().take(REPEATS.saturating_add(1));
        let run = run_of(newest, self.seq(), |seq| seq.checked_sub(1));
        for count in (2..=run).rev() {
            let wire = self.bundle(self.kept.len().saturating_sub(count), count);
            if let datagram @ Packet::Datagram(_) = self.packet(wire)? {
                return Ok(Some(datagram));
            }
        }
        Ok(None)
    }

    fn keep(&mut self, change: Kept) {
        self.kept_bytes = self.kept_bytes.saturating_add(change.entry.len());
        self.kept.push_back(change);
        while self.kept.len() > MAX_BUNDLE_DELTAS || self.kept_bytes > MAX_BUNDLE_BYTES {
            let Some(oldest) = self.kept.pop_front() else {
                break;
            };
            self.kept_bytes = self.kept_bytes.saturating_sub(oldest.entry.len());
        }
    }

    /// The two last states as an answer to `have`.
    fn pair(&self, have: u64) -> Result<Option<Vec<u8>>, StreamError> {
        let Some(chain) = &self.steps.chain else {
            return Ok(None);
        };
        let codec = &self.steps.codec;
        let (mut older, mut step) = (Vec::new(), Vec::new());
        let before = chain.step_to(chain.tick)?.before;
        let mut changed = false;
        if let Some(state) = chain.older() {
            codec.encode_snapshot(state, &mut older)?;
            let alone = Step {
                ticks: before,
                before: 0,
            };
            changed =
                codec.encode_delta(None, state, &chain.last, alone, &mut step)? == Delta::Changed;
        } else {
            codec.encode_snapshot(&chain.last, &mut older)?;
        }
        let limits = &self.config.limits;
        let most = limits
            .max_snapshot_bytes
            .saturating_add(limits.max_delta_bytes);
        if older.len() > limits.max_snapshot_bytes || older.len().saturating_add(step.len()) > most
        {
            return Err(StreamError::TooLarge("a pair of snapshots"));
        }
        let mut wire = Vec::new();
        Frame::SnapshotPair(SnapshotPair {
            origin: self.steps.origin,
            answers: have,
            seq: chain.seq,
            tick: chain.tick,
            ticks: before,
            hash: codec.state_hash(&chain.last)?,
            older: &older,
            step: changed.then_some(&step),
        })
        .encode(&mut wire);
        Ok(Some(wire))
    }

    fn packet(&self, wire: Vec<u8>) -> Result<Packet, StreamError> {
        let bytes = self.finish(wire)?;
        Ok(if bytes.len() > MAX_DATAGRAM_BYTES {
            Packet::Stream(bytes)
        } else {
            Packet::Datagram(bytes)
        })
    }

    #[cfg(feature = "log-write")]
    fn finish(&self, mut wire: Vec<u8>) -> Result<Arc<[u8]>, StreamError> {
        /// Below this, packing gains too little for its time.
        const WORTH_PACKING: usize = 384;
        if self.config.packed && wire.len() >= WORTH_PACKING {
            // Each tick is packed for everybody and must be quick; an answer is rare.
            let level = if wire.len() > 4 * MAX_DATAGRAM_BYTES {
                3
            } else {
                1
            };
            crate::frame::pack(&mut wire, 0, level)?;
        }
        share(wire)
    }

    #[cfg(not(feature = "log-write"))]
    #[expect(
        clippy::unused_self,
        reason = "packing, which the feature `log-write` adds, needs it"
    )]
    fn finish(&self, wire: Vec<u8>) -> Result<Arc<[u8]>, StreamError> {
        share(wire)
    }
}

/// How many steps stand in a row, from the one numbered `first` on; `on` leads from each number to the next.
fn run_of<'a>(
    steps: impl Iterator<Item = &'a Kept>,
    first: u64,
    on: fn(u64) -> Option<u64>,
) -> usize {
    let (mut next, mut run) = (Some(first), 0usize);
    for step in steps {
        if Some(step.seq) != next {
            break;
        }
        next = on(step.seq);
        run = run.saturating_add(1);
    }
    run
}

/// The bytes for all who get them. That they have a limit spares std a panic, should they not fit the memory with their counters.
fn share(wire: Vec<u8>) -> Result<Arc<[u8]>, StreamError> {
    if wire.len() > MAX_WIRE_BYTES {
        return Err(StreamError::TooLarge("a frame"));
    }
    Ok(wire.into())
}

/// What a publisher knows of one peer. All times are the caller's, from one start that it chooses. It is no `Copy`: what is counted
/// in a copy is lost.
#[derive(Clone, Debug)]
pub struct Listener {
    heard: Duration,
    lost: Option<Duration>,
    /// Up to when its questions are answered already, at one each [`ANSWER_EVERY`]; in nanoseconds.
    answered: u128,
}

impl Listener {
    pub const fn new(now: Duration) -> Self {
        Self {
            heard: now,
            lost: None,
            answered: 0,
        }
    }

    /// Takes in what the peer says. Both a question and a hint that names a loss ask for repeats: a peer can only see that a repeat
    /// has saved a step once repeats are sent.
    pub const fn hear(&mut self, now: Duration, frame: &ControlFrame) {
        self.heard = now;
        if let ControlFrame::CatchUp { have: 1.., .. } | ControlFrame::LossHint { ticks: 1.. } =
            frame
        {
            self.lost = Some(now);
        }
    }

    /// Whether a question is to be answered now, which then counts.
    fn may_ask(&mut self, now: Duration) -> bool {
        let now = now.as_nanos();
        let answered = self.answered.max(now);
        let may_ask = answered.saturating_sub(now) <= ANSWERS_AHEAD.as_nanos();
        if may_ask {
            self.answered = answered.saturating_add(ANSWER_EVERY.as_nanos());
        }
        may_ask
    }

    /// Whether the peer gets [`Told::repeated`].
    pub fn wants_repeats(&self, now: Duration) -> bool {
        self.lost
            .is_some_and(|lost| !has_passed(REPEAT_FOR, lost, now))
    }

    /// Whether the peer is to be let go. Its connection alone does not tell: one can outlive the page that opened it.
    pub fn is_gone(&self, now: Duration) -> bool {
        has_passed(SILENCE, self.heard, now)
    }
}

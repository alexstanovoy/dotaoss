//! The receiving side of a live stream. It shows states in order, mends gaps, and never goes back in time.

#[cfg(feature = "log")]
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use crate::StreamError;
use crate::chain::{Chain, check, has_passed};
use crate::codec::{Codec, Step};
use crate::control::ControlFrame;
use crate::frame::{
    Change, Frame, FrameLimits, Lead, MAX_BUNDLE_DELTAS, Origin, Snapshot, SnapshotPair, TickSync,
};
use crate::pending::Pending;
#[cfg(feature = "log")]
use crate::{frame::Tag, unpack::Unpacking};

/// How far ahead of the last state a step may be to be kept.
const MAX_AHEAD: u64 = 4_096;
/// Most bytes of the steps that wait.
const MAX_PENDING_BYTES: usize = 8 * 1024 * 1024;
/// How many packets may come while a step is missing before it is asked for: two that changed places need no question.
const GRACE: u32 = 3;
/// How long an answer may take.
pub(crate) const RETRY: Duration = Duration::from_millis(500);
/// How many frames may be unpacked at a time, each of which takes more than one call.
#[cfg(feature = "log")]
const MAX_UNPACKING: usize = 4;
/// How often losses are told. A publisher lets a peer go that is silent for three times as long. It is told in time and not in
/// ticks, which stand still in a pause.
const HINT_EVERY: Duration = Duration::from_secs(10);

/// A state to show.
#[derive(Debug)]
pub struct Shown<S> {
    /// Never less than that of the state shown before.
    pub tick: u32,
    pub state: Arc<S>,
}

impl<S> Clone for Shown<S> {
    fn clone(&self) -> Self {
        Self {
            tick: self.tick,
            state: Arc::clone(&self.state),
        }
    }
}

/// What the caller has to do, in this order.
#[derive(Debug)]
pub enum Action<S> {
    Show(Shown<S>),
    /// Send this to the publisher, reliably.
    Send(ControlFrame),
}

/// A step or a whole state that waits for the one before it.
struct Waiting {
    tick: u32,
    hash: Option<u64>,
    /// None for a whole state, which has no step.
    ticks: Option<u32>,
    bytes: Vec<u8>,
}

/// The subscriber of one stream at a time. All times are the caller's, from one start that it chooses.
pub struct Subscriber<C: Codec> {
    codec: C,
    limits: FrameLimits,
    stream: u16,
    /// The newest publisher that was heard; zero before the first.
    incarnation: u32,
    chain: Option<Chain<C::State>>,
    pending: Pending<Waiting, MAX_BUNDLE_DELTAS>,
    /// The newest tick that was shown, on any stream.
    shown: Option<u32>,
    /// A state did not match what was sent: a whole one has to come. If that does not match either, nothing can help.
    distrust: bool,
    differs: bool,
    /// The step after the last state is missing since then, and how many packets came meanwhile.
    behind: Option<(Duration, u32)>,
    /// The last question, and when it was asked.
    asked: Option<(Duration, ControlFrame)>,
    /// Steps that were lost since the last hint, and when that was.
    lost: u32,
    hinted: Option<Duration>,
    /// Large frames in the order in which they came. The first one goes on with each call. None takes the place of another, for who
    /// sent it and what it holds is known in the end alone.
    #[cfg(feature = "log")]
    unpacking: VecDeque<(Lead, Unpacking)>,
}

impl<C: Codec> Subscriber<C> {
    pub const fn new(codec: C, stream: u16, limits: FrameLimits) -> Self {
        Self {
            codec,
            limits,
            stream,
            incarnation: 0,
            chain: None,
            pending: Pending::new(MAX_PENDING_BYTES),
            shown: None,
            distrust: false,
            differs: false,
            behind: None,
            asked: None,
            lost: 0,
            hinted: None,
            #[cfg(feature = "log")]
            unpacking: VecDeque::new(),
        }
    }

    pub const fn stream(&self) -> u16 {
        self.stream
    }

    /// The number of the last state; zero if there is none that can be trusted.
    pub fn have(&self) -> u64 {
        match &self.chain {
            Some(chain) if !self.distrust => chain.seq,
            _ => 0,
        }
    }

    /// Follows another stream from now on, or the same one from its start. What is shown still never goes back in time.
    pub fn switch(&mut self, stream: u16) {
        self.stream = stream;
        self.differs = false;
        self.renew(0);
        #[cfg(feature = "log")]
        self.unpacking.clear();
    }

    /// Takes in one frame. An error says that it was refused, and everything is as it was before; only
    /// [`StreamError::CodecsDiffer`] stays until [`Self::switch`].
    pub fn on_bytes(
        &mut self,
        now: Duration,
        bytes: &[u8],
        out: &mut Vec<Action<C::State>>,
    ) -> Result<(), StreamError> {
        if self.differs {
            return Err(StreamError::CodecsDiffer);
        }
        let (lead, body) = Lead::split(bytes)?;
        if !lead.packed {
            return self.on_body(now, lead, body, out);
        }
        #[cfg(feature = "log")]
        {
            let limit = lead.max_body_bytes(&self.limits);
            let mut unpacking = Unpacking::new(body.to_vec(), limit);
            if unpacking.proceed()? {
                return self.on_body(now, lead, &unpacking.unpacked, out);
            }
            if self.unpacking.len() < MAX_UNPACKING {
                self.unpacking.push_back((lead, unpacking));
            } else if let Some(last) = self.unpacking.back_mut()
                && lead.tag == Tag::SnapshotPair
                && last.0.tag != Tag::SnapshotPair
            {
                // One too many is as good as lost, and asked for like what is. So the answer must not be that one.
                *last = (lead, unpacking);
            }
            Ok(())
        }
        #[cfg(not(feature = "log"))]
        {
            Err(StreamError::Packed)
        }
    }

    /// Does what is due without a frame: asks, asks again, tells losses, and goes on with a large frame. To be called often, such as
    /// each time a picture is drawn. Whether there is more to unpack at once.
    pub fn poll(
        &mut self,
        now: Duration,
        out: &mut Vec<Action<C::State>>,
    ) -> Result<bool, StreamError> {
        if self.differs {
            return Err(StreamError::CodecsDiffer);
        }
        let more = self.go_on(now, out)?;
        let overdue = self
            .behind
            .is_some_and(|(since, _)| has_passed(RETRY, since, now));
        if self.have() == 0 || overdue {
            self.ask(now, out);
        }
        let hinted = *self.hinted.get_or_insert(now);
        if has_passed(HINT_EVERY, hinted, now) {
            let ticks = std::mem::take(&mut self.lost);
            out.push(Action::Send(ControlFrame::LossHint { ticks }));
            self.hinted = Some(now);
        }
        Ok(more)
    }

    /// Unpacks a part of the first large frame and takes the frame in once it is whole. Whether there is more to unpack.
    #[cfg(feature = "log")]
    fn go_on(
        &mut self,
        now: Duration,
        out: &mut Vec<Action<C::State>>,
    ) -> Result<bool, StreamError> {
        let Some((lead, mut unpacking)) = self.unpacking.pop_front() else {
            return Ok(false);
        };
        if unpacking.proceed()? {
            self.on_body(now, lead, &unpacking.unpacked, out)?;
        } else {
            self.unpacking.push_front((lead, unpacking));
        }
        Ok(self.is_unpacking())
    }

    /// Whether what is missing may have come already.
    #[cfg(feature = "log")]
    fn is_unpacking(&self) -> bool {
        !self.unpacking.is_empty()
    }

    #[cfg(not(feature = "log"))]
    #[expect(
        clippy::unnecessary_wraps,
        clippy::unused_self,
        reason = "unpacking, which the feature `log` adds, needs both"
    )]
    fn go_on(
        &mut self,
        _now: Duration,
        _out: &mut Vec<Action<C::State>>,
    ) -> Result<bool, StreamError> {
        Ok(false)
    }

    #[cfg(not(feature = "log"))]
    #[expect(
        clippy::unused_self,
        reason = "unpacking, which the feature `log` adds, needs it"
    )]
    const fn is_unpacking(&self) -> bool {
        false
    }

    fn on_body(
        &mut self,
        now: Duration,
        lead: Lead,
        body: &[u8],
        out: &mut Vec<Action<C::State>>,
    ) -> Result<(), StreamError> {
        match Frame::read(lead, body, &self.limits)? {
            Frame::Snapshot(snapshot) => {
                if self.hears(snapshot.origin) {
                    self.on_snapshot(now, &snapshot, out)?;
                }
            }
            Frame::Delta(origin, change) => {
                if self.hears(origin) {
                    self.on_changes(now, &[change], out);
                }
            }
            Frame::Bundle(bundle) => {
                if self.hears(bundle.origin) {
                    self.on_changes(now, &bundle.changes, out);
                }
            }
            // Only the end of a chunk in a log stands for no state.
            Frame::TickSync(sync) if sync.seq == 0 => return Err(StreamError::OutOfRange),
            Frame::TickSync(sync) => {
                if self.hears(sync.origin) {
                    self.on_sync(now, &sync, out);
                }
            }
            Frame::SnapshotPair(pair) => {
                if self.hears(pair.origin) {
                    self.on_pair(now, &pair, out)?;
                }
            }
            Frame::Sideband(_) => return Err(StreamError::UnknownTag(8)),
        }
        Ok(())
    }

    /// Whether a frame is from the publisher to follow. One of a newer publisher starts everything anew, whichever frame it is.
    fn hears(&mut self, origin: Origin) -> bool {
        if origin.stream != self.stream || origin.incarnation < self.incarnation {
            return false;
        }
        if origin.incarnation > self.incarnation {
            self.renew(origin.incarnation);
        }
        true
    }

    /// Forgets all but what was shown.
    fn renew(&mut self, incarnation: u32) {
        self.incarnation = incarnation;
        self.chain = None;
        self.pending.clear();
        self.distrust = false;
        self.behind = None;
        self.asked = None;
    }

    fn on_changes(
        &mut self,
        now: Duration,
        changes: &[Change<'_>],
        out: &mut Vec<Action<C::State>>,
    ) {
        let have = self.have();
        let last = changes.last().map(|change| change.seq);
        for change in changes.iter().filter(|change| change.seq > have) {
            if have > 0 && change.seq.saturating_sub(have) > MAX_AHEAD {
                // It was away for minutes: what comes now will not meet what it has.
                self.fall_behind(now);
                continue;
            }
            let step = Waiting {
                tick: change.tick,
                hash: change.hash,
                ticks: Some(change.ticks),
                bytes: change.payload.to_vec(),
            };
            let new = self.pending.insert(change.seq, change.payload.len(), step);
            // A step that comes first as a repeat was lost on its own way.
            if new && have > 0 && last != Some(change.seq) {
                self.lost = self.lost.saturating_add(1);
            }
        }
        self.catch_up(now, out);
    }

    /// A whole state that is sent unasked takes the place of a step: it waits for the steps before it, whose events it does not
    /// know.
    fn on_snapshot(
        &mut self,
        now: Duration,
        snapshot: &Snapshot<'_>,
        out: &mut Vec<Action<C::State>>,
    ) -> Result<(), StreamError> {
        let have = self.have();
        if have == 0 {
            let state = self.codec.decode_snapshot(snapshot.state);
            let chain = state.map(|state| Chain::new(snapshot.seq, snapshot.tick, Arc::new(state)));
            return self.install(now, snapshot.seq, snapshot.hash, chain, out);
        }
        if snapshot.seq > have {
            let whole = Waiting {
                tick: snapshot.tick,
                hash: Some(snapshot.hash),
                ticks: None,
                bytes: snapshot.state.to_vec(),
            };
            self.pending
                .insert(snapshot.seq, snapshot.state.len(), whole);
            self.catch_up(now, out);
        }
        Ok(())
    }

    fn on_pair(
        &mut self,
        now: Duration,
        pair: &SnapshotPair<'_>,
        out: &mut Vec<Action<C::State>>,
    ) -> Result<(), StreamError> {
        // An answer to another question would jump over steps that are on their way.
        let have = self.have();
        if have > 0 && (pair.answers != have || pair.seq <= have) {
            return Ok(());
        }
        let chain = self.read_pair(pair);
        self.install(now, pair.seq, pair.hash, chain, out)
    }

    fn read_pair(&self, pair: &SnapshotPair<'_>) -> Result<Chain<C::State>, StreamError> {
        let older = Arc::new(self.codec.decode_snapshot(pair.older)?);
        let (seq, tick) = (pair.seq, pair.tick);
        if pair.ticks == 0 {
            return Ok(Chain::new(seq, tick, older));
        }
        let step = Step {
            ticks: pair.ticks,
            before: 0,
        };
        let last = match pair.step {
            Some(bytes) => self.codec.decode_delta(None, &older, step, bytes)?,
            None => self.codec.advance(&older, pair.ticks),
        };
        let mut chain = Chain::new(seq, tick.saturating_sub(pair.ticks), older);
        chain.follow::<C>(seq, pair.ticks, Arc::new(last));
        Ok(chain)
    }

    /// Starts from a whole state, if it is the one that was sent.
    fn install(
        &mut self,
        now: Duration,
        seq: u64,
        hash: u64,
        read: Result<Chain<C::State>, StreamError>,
        out: &mut Vec<Action<C::State>>,
    ) -> Result<(), StreamError> {
        // Even when the last state is not trusted, what is older than it does not take its place.
        if self.chain.as_ref().is_some_and(|chain| seq < chain.seq) {
            return Ok(());
        }
        let good = read.and_then(|chain| {
            check(&self.codec, &*chain.last, Some(hash))?;
            Ok(chain)
        });
        let Ok(chain) = good else {
            if self.distrust {
                self.differs = true;
                return Err(StreamError::CodecsDiffer);
            }
            self.doubt(now, out);
            return Ok(());
        };
        let (tick, state) = (chain.tick, Arc::clone(&chain.last));
        self.chain = Some(chain);
        self.distrust = false;
        self.behind = None;
        self.show(tick, state, out);
        self.catch_up(now, out);
        Ok(())
    }

    fn on_sync(&mut self, now: Duration, sync: &TickSync, out: &mut Vec<Action<C::State>>) {
        let have = self.have();
        let Some(chain) = self.chain.as_ref().filter(|_| have > 0) else {
            return self.ask(now, out);
        };
        if sync.seq > have {
            // It is told some time after the step it speaks of, which therefore is not just late.
            self.fall_behind(now);
            if !self.is_unpacking() {
                self.ask(now, out);
            }
            return;
        }
        if sync.seq < have || sync.tick < chain.tick {
            return;
        }
        let state = chain.at(&self.codec, sync.tick);
        if check(&self.codec, &*state, sync.hash).is_err() {
            return self.doubt(now, out);
        }
        if self.shown != Some(sync.tick) {
            self.show(sync.tick, state, out);
        }
    }

    /// Goes on with the steps that wait, as far as they follow each other, and asks for what is missing.
    fn catch_up(&mut self, now: Duration, out: &mut Vec<Action<C::State>>) {
        while let Some(chain) = self.chain.as_mut().filter(|_| !self.distrust) {
            let Some(next) = self.pending.take_next(chain.seq) else {
                break;
            };
            if follow(&self.codec, chain, &next).is_err() {
                return self.doubt(now, out);
            }
            let state = Arc::clone(&chain.last);
            self.behind = None;
            self.show(next.tick, state, out);
        }
        if self.have() == 0 {
            return self.ask(now, out);
        }
        if self.pending.is_empty() && self.behind.is_none_or(|(_, late)| late < GRACE) {
            self.behind = None;
            return;
        }
        let (_, late) = self.behind.get_or_insert((now, 0));
        *late = late.saturating_add(1);
        // While something is unpacked it is asked for only when that takes too long, which `poll` sees.
        if *late > GRACE && !self.is_unpacking() {
            self.ask(now, out);
        }
    }

    /// Something is missing for sure, and was so before if it was missing already.
    fn fall_behind(&mut self, now: Duration) {
        let since = self.behind.map_or(now, |(since, _)| since);
        self.behind = Some((since, GRACE));
    }

    fn doubt(&mut self, now: Duration, out: &mut Vec<Action<C::State>>) {
        self.distrust = true;
        self.ask(now, out);
    }

    /// Asks for what follows the last good state, unless that was asked for just now.
    fn ask(&mut self, now: Duration, out: &mut Vec<Action<C::State>>) {
        let question = ControlFrame::CatchUp {
            stream: self.stream,
            incarnation: self.incarnation,
            have: self.have(),
        };
        let asked_just_now = self
            .asked
            .is_some_and(|(asked, last)| last == question && !has_passed(RETRY, asked, now));
        if !asked_just_now {
            self.asked = Some((now, question));
            out.push(Action::Send(question));
        }
    }

    /// Shows a state, unless a later one was shown: then it is what the next ones follow, and no more.
    fn show(&mut self, tick: u32, state: Arc<C::State>, out: &mut Vec<Action<C::State>>) {
        if self.shown.is_none_or(|shown| shown <= tick) {
            self.shown = Some(tick);
            out.push(Action::Show(Shown { tick, state }));
        }
    }
}

/// Goes on to a step or a whole state that has waited.
fn follow<C: Codec>(
    codec: &C,
    chain: &mut Chain<C::State>,
    next: &Waiting,
) -> Result<(), StreamError> {
    let seq = chain.seq.checked_add(1).ok_or(StreamError::Exhausted)?;
    if let Some(ticks) = next.ticks {
        return chain.apply(
            codec,
            &Change {
                seq,
                tick: next.tick,
                ticks,
                hash: next.hash,
                payload: &next.bytes,
            },
        );
    }
    chain.step_to(next.tick)?;
    let state = codec.decode_snapshot(&next.bytes)?;
    check(codec, &state, next.hash)?;
    *chain = Chain::new(seq, next.tick, Arc::new(state));
    Ok(())
}

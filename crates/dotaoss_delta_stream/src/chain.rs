//! What the next step is foretold from. A publisher, its subscribers, the writer of a log and its reader all keep it here, so that
//! they cannot differ in it.

use std::sync::Arc;
use std::time::Duration;

use crate::StreamError;
use crate::codec::{Codec, Delta, Step};
use crate::frame::{Change, Frame, FrameLimits, Origin, Snapshot, TickSync};

/// Ticks between two state hashes.
pub const HASH_TICKS: u32 = 90;
/// Ticks without a change after which a [`TickSync`] is due. In a pause, where ticks stand still, as many calls without a change
/// count as much: whoever has lost the last step learns of it by that alone.
pub const SYNC_TICKS: u32 = 15;

/// Whether `now` is `time` or more after `then`. Counted in nanoseconds: the difference of two `Duration`s can panic, as far as a
/// compiler sees.
pub(crate) const fn has_passed(time: Duration, then: Duration, now: Duration) -> bool {
    now.as_nanos().saturating_sub(then.as_nanos()) >= time.as_nanos()
}

/// The last state of a stream, and the one before it where that foretells.
pub(crate) struct Chain<S> {
    pub seq: u64,
    pub tick: u32,
    pub last: Arc<S>,
    older: Option<(Arc<S>, u32)>,
}

impl<S> Chain<S> {
    /// A chain that starts at a whole state.
    pub const fn new(seq: u64, tick: u32, last: Arc<S>) -> Self {
        Self {
            seq,
            tick,
            last,
            older: None,
        }
    }

    pub fn older(&self) -> Option<&S> {
        self.older.as_ref().map(|(older, _)| &**older)
    }

    /// The step that leads from here to `tick`.
    pub fn step_to(&self, tick: u32) -> Result<Step, StreamError> {
        let ticks = tick
            .checked_sub(self.tick)
            .ok_or(StreamError::TickWentBack {
                last: self.tick,
                next: tick,
            })?;
        let before = self.older.as_ref().map_or(0, |(_, ticks)| *ticks);
        Ok(Step { ticks, before })
    }

    /// Goes on to the next state. A step of no time foretells nothing: it moves neither the older state nor the step to it.
    pub fn follow<C: Codec<State = S>>(&mut self, seq: u64, ticks: u32, next: Arc<S>) {
        let previous = std::mem::replace(&mut self.last, next);
        if C::TWO_STEP && ticks > 0 {
            self.older = Some((previous, ticks));
        }
        self.seq = seq;
        self.tick = self.tick.saturating_add(ticks);
    }

    /// The last state as it is at a later `tick`, if nothing has changed since.
    pub fn at<C: Codec<State = S>>(&self, codec: &C, tick: u32) -> Arc<S> {
        match tick.saturating_sub(self.tick) {
            0 => Arc::clone(&self.last),
            ticks => Arc::new(codec.advance(&self.last, ticks)),
        }
    }

    /// Reads a step and goes on to where it leads.
    pub fn apply<C: Codec<State = S>>(
        &mut self,
        codec: &C,
        change: &Change<'_>,
    ) -> Result<(), StreamError> {
        let step = self.step_to(change.tick)?;
        if self.seq.checked_add(1) != Some(change.seq) || step.ticks != change.ticks {
            return Err(StreamError::Gap);
        }
        let next = codec.decode_delta(self.older(), &self.last, step, change.payload)?;
        check(codec, &next, change.hash)?;
        self.follow::<C>(change.seq, step.ticks, Arc::new(next));
        Ok(())
    }
}

/// That a state has the hash that was sent with it, if one was.
pub(crate) fn check<C: Codec>(
    codec: &C,
    state: &C::State,
    sent: Option<u64>,
) -> Result<(), StreamError> {
    match sent {
        Some(sent) if codec.state_hash(state)? != sent => Err(StreamError::WrongHash),
        _ => Ok(()),
    }
}

/// A state that was told.
#[cfg(feature = "log-write")]
pub(crate) struct Mark<S> {
    seq: u64,
    tick: u32,
    state: Arc<S>,
}

/// The sending side: makes each tick into the frame that tells it.
pub(crate) struct Steps<C: Codec> {
    pub codec: C,
    pub origin: Origin,
    pub limits: FrameLimits,
    pub chain: Option<Chain<C::State>>,
    /// The newest state and its tick, told or not.
    newest: Option<(u32, Arc<C::State>)>,
    /// The ticks of the last frame and of the last one with a hash.
    told: u32,
    hashed: u32,
    /// How many calls made no frame since the last one.
    quiet: u32,
    payload: Vec<u8>,
}

impl<C: Codec> Steps<C> {
    pub const fn new(codec: C, origin: Origin, limits: FrameLimits) -> Self {
        Self {
            codec,
            origin,
            limits,
            chain: None,
            newest: None,
            told: 0,
            hashed: 0,
            quiet: 0,
            payload: Vec::new(),
        }
    }

    /// The newest tick.
    pub fn tick(&self) -> Option<u32> {
        self.newest.as_ref().map(|(tick, _)| *tick)
    }

    /// That time does not go back to `tick`.
    pub fn check_tick(&self, next: u32) -> Result<(), StreamError> {
        match self.tick() {
            Some(last) if next < last => Err(StreamError::TickWentBack { last, next }),
            _ => Ok(()),
        }
    }

    /// The frame of the next tick: a step, a whole state where a step would pass its limit, or from time to time the word that
    /// nothing has changed. An error leaves everything as it was.
    pub fn next(
        &mut self,
        tick: u32,
        state: Arc<C::State>,
    ) -> Result<Option<Frame<'_>>, StreamError> {
        self.check_tick(tick)?;
        let Some(chain) = &self.chain else {
            return self.whole(tick, state).map(Some);
        };
        let step = chain.step_to(tick)?;
        self.payload.clear();
        let delta =
            self.codec
                .encode_delta(chain.older(), &chain.last, &state, step, &mut self.payload)?;
        let hash_due = tick.saturating_sub(self.hashed) >= HASH_TICKS;
        if delta == Delta::Unchanged {
            let quiet = self.quiet.saturating_add(1);
            let still = quiet.max(tick.saturating_sub(self.told));
            if !hash_due && still < SYNC_TICKS {
                self.newest = Some((tick, state));
                self.quiet = quiet;
                return Ok(None);
            }
            let seq = chain.seq;
            let hash = self.hash(hash_due, &state)?;
            self.tell(tick, state, hash);
            return Ok(Some(Frame::TickSync(TickSync {
                origin: self.origin,
                seq,
                tick,
                hash,
            })));
        }
        if self.payload.len() > self.limits.max_delta_bytes {
            return self.whole(tick, state).map(Some);
        }
        let seq = chain.seq.checked_add(1).ok_or(StreamError::Exhausted)?;
        let hash = self.hash(hash_due, &state)?;
        if let Some(chain) = &mut self.chain {
            chain.follow::<C>(seq, step.ticks, Arc::clone(&state));
        }
        self.tell(tick, state, hash);
        let change = Change {
            seq,
            tick,
            ticks: step.ticks,
            hash,
            payload: &self.payload,
        };
        Ok(Some(Frame::Delta(self.origin, change)))
    }

    /// A whole state, from which the steps start anew. An error leaves everything as it was.
    pub fn whole(&mut self, tick: u32, state: Arc<C::State>) -> Result<Frame<'_>, StreamError> {
        self.check_tick(tick)?;
        let before = self.chain.as_ref().map_or(0, |chain| chain.seq);
        let seq = before.checked_add(1).ok_or(StreamError::Exhausted)?;
        self.payload.clear();
        self.codec.encode_snapshot(&state, &mut self.payload)?;
        if self.payload.len() > self.limits.max_snapshot_bytes {
            return Err(StreamError::TooLarge("a snapshot"));
        }
        let hash = self.codec.state_hash(&state)?;
        self.chain = Some(Chain::new(seq, tick, Arc::clone(&state)));
        self.tell(tick, state, Some(hash));
        Ok(Frame::Snapshot(Snapshot {
            origin: self.origin,
            seq,
            tick,
            hash,
            state: &self.payload,
        }))
    }

    /// The newest state, to end a chunk with.
    #[cfg(feature = "log-write")]
    pub fn mark(&self) -> Option<Mark<C::State>> {
        let (chain, (tick, state)) = (self.chain.as_ref()?, self.newest.as_ref()?);
        Some(Mark {
            seq: chain.seq,
            tick: *tick,
            state: Arc::clone(state),
        })
    }

    /// The word that ends a chunk: the hash of its last state once more, so that all steps up to it can be checked. Where there is
    /// no state, or the codec cannot hash the last one, it names none (`seq` is zero) and stands for the records alone. That cannot
    /// fail: the same state would be refused again with every try, and the log could neither go on nor end.
    #[cfg(feature = "log-write")]
    pub fn closing(&self, last: Option<&Mark<C::State>>, tick: u32) -> Frame<'static> {
        let hashed = last.and_then(|last| {
            let hash = self.codec.state_hash(&last.state).ok()?;
            Some((last.seq, last.tick, hash))
        });
        let (seq, tick, hash) = hashed.unwrap_or((0, tick, 0));
        Frame::TickSync(TickSync {
            origin: self.origin,
            seq,
            tick,
            hash: Some(hash),
        })
    }

    fn hash(&self, due: bool, state: &C::State) -> Result<Option<u64>, StreamError> {
        due.then(|| self.codec.state_hash(state)).transpose()
    }

    fn tell(&mut self, tick: u32, state: Arc<C::State>, hash: Option<u64>) {
        self.newest = Some((tick, state));
        self.told = tick;
        self.quiet = 0;
        if hash.is_some() {
            self.hashed = tick;
        }
    }
}

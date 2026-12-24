//! What a viewer starting at a keyframe needs: the records of the match so far that the records
//! of later ticks do not tell again, kept by the writer as it records them.

use std::collections::{BTreeMap, VecDeque};

use dotaoss_proto::{ReplayRecord, ServerMsg, Tick};

/// Seconds of game between two keyframes: the most a seek replays after landing on one.
pub(super) const INTERVAL: dotaoss_proto::GameSpan = dotaoss_proto::GameSpan::from_millis(30_000);
pub const KEYFRAME_SECONDS: u32 = INTERVAL.millis() / 1000;

/// Most bytes of records before the first snapshot a keyframe repeats; a stream whose opening
/// is longer gets no keyframes and is read from its start.
const MAX_PROLOGUE_BYTES: usize = 4 << 20;

/// Chat lines a keyframe repeats: as many as a client's chat log holds.
const MAX_CHAT_LINES: usize = 100;

/// Departures a keyframe repeats: every seat leaves at most once.
const MAX_LEAVES: usize = 64;

/// The state records whose latest one tells a viewer everything of their kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Latest {
    SeatName(u8),
    SeatIdentity(u8),
    TimeLimit,
    Camera(u8),
    Quickbuy(u8),
}

/// The join set, as encoded record frames.
#[derive(Default)]
pub(super) struct Join {
    /// Every record before the first snapshot but the header: the match's opening.
    prologue: Vec<Vec<u8>>,
    prologue_bytes: usize,
    /// Whether the first snapshot was recorded: the prologue is complete.
    started: bool,
    /// Whether the opening outgrew [`MAX_PROLOGUE_BYTES`]: the stream gets no keyframes.
    overflow: bool,
    latest: BTreeMap<Latest, Vec<u8>>,
    leaves: Vec<Vec<u8>>,
    chat: VecDeque<Vec<u8>>,
    /// The latest side facts and their tick: told only with the snapshot of that tick.
    side_facts: Option<(Tick, Vec<u8>)>,
    /// The latest Workshop castability per side and its tick: told only with the snapshot of that tick.
    castability: [Option<(Tick, Vec<u8>)>; 2],
    snapshot: Option<Vec<u8>>,
}

impl Join {
    /// Takes in a record written to the stream, `frame` being its encoded bytes.
    pub(super) fn observe(&mut self, record: &ReplayRecord, frame: &[u8]) {
        if !self.started {
            self.prologue_bytes += frame.len();
            self.overflow |= self.prologue_bytes > MAX_PROLOGUE_BYTES;
            if !self.overflow {
                self.prologue.push(frame.to_vec());
            }
            return;
        }
        let key = match record {
            ReplayRecord::SeatName { slot, .. } => Latest::SeatName(slot.index()),
            ReplayRecord::Msg(ServerMsg::SeatIdentity(identity)) => {
                Latest::SeatIdentity(identity.slot.index())
            }
            ReplayRecord::Msg(ServerMsg::TimeLimitNear { .. }) => Latest::TimeLimit,
            ReplayRecord::Msg(ServerMsg::WorkshopCastability(view)) => {
                if let Some(side) = match view.team {
                    dotaoss_proto::Team::Radiant => Some(0),
                    dotaoss_proto::Team::Dire => Some(1),
                    _ => None,
                } {
                    self.castability[side] = Some((view.tick, frame.to_vec()));
                }
                return;
            }
            ReplayRecord::Camera { slot, .. } => Latest::Camera(slot.index()),
            ReplayRecord::Quickbuy { slot, .. } => Latest::Quickbuy(slot.index()),
            ReplayRecord::SideFacts(facts) => {
                self.side_facts = Some((facts.tick, frame.to_vec()));
                return;
            }
            ReplayRecord::Leave { .. } | ReplayRecord::Msg(ServerMsg::ParticipantLeft { .. }) => {
                if self.leaves.len() < MAX_LEAVES {
                    self.leaves.push(frame.to_vec());
                }
                return;
            }
            ReplayRecord::Heard(_) | ReplayRecord::Msg(ServerMsg::Heard(_)) => {
                if self.chat.len() == MAX_CHAT_LINES {
                    self.chat.pop_front();
                }
                self.chat.push_back(frame.to_vec());
                return;
            }
            _ => return,
        };
        self.latest.insert(key, frame.to_vec());
    }

    /// Takes in a snapshot written to the stream as `frame`.
    pub(super) fn observe_snapshot(&mut self, frame: Vec<u8>) {
        self.started = true;
        self.snapshot = Some(frame);
    }

    /// The records a keyframe after the snapshot of `tick` carries, in the order a viewer takes
    /// them in; none when the stream cannot have keyframes.
    pub(super) fn records(&self, tick: Tick) -> Option<Vec<Vec<u8>>> {
        if self.overflow {
            return None;
        }
        let snapshot = self.snapshot.as_ref()?;
        // The opening, then the snapshot (its side facts on the record before it), then the
        // state told since: a viewer holds a world before it is told what changed in it.
        let mut records: Vec<Vec<u8>> = self.prologue.clone();
        if let Some((_, facts)) = self.side_facts.as_ref().filter(|(at, _)| *at == tick) {
            records.push(facts.clone());
        }
        records.push(snapshot.clone());
        records.extend(self.leaves.iter().cloned());
        records.extend(self.chat.iter().cloned());
        records.extend(self.latest.values().cloned());
        for entry in self.castability.iter().flatten() {
            if entry.0 == tick {
                records.push(entry.1.clone());
            }
        }
        Some(records)
    }
}

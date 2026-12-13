//! Keyframes in a replay's stream: what a reader reading it from its start passes over.

use dotaoss_proto::ReplayRecord;

/// Tells a reader that reads a replay from its start which records to take: not a
/// [`ReplayRecord::Keyframe`] nor the join set after it, which repeats for a viewer starting
/// there what the records before it told.
#[derive(Clone, Copy, Debug, Default)]
pub struct JoinSkip {
    skip: u32,
}

impl JoinSkip {
    /// Whether the record that comes next in file order is one to take.
    pub fn admits(&mut self, record: &ReplayRecord) -> bool {
        if self.skip > 0 {
            self.skip -= 1;
            return false;
        }
        if let ReplayRecord::Keyframe { records, .. } = record {
            self.skip = *records;
            return false;
        }
        true
    }
}

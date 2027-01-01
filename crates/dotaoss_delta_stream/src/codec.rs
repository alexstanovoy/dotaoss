//! What an application tells the stream about its states.

use crate::StreamError;

/// How many ticks lie between the states of a step. A reader takes both numbers from a server or a file as they are, and nothing
/// holds them but their type: a codec must neither loop that often nor let a product with them overflow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step {
    /// From the previous state to the next one. Zero in a pause: the state changes and time does not.
    pub ticks: u32,
    /// From the older state to the previous one. Zero if and only if there is no older state.
    pub before: u32,
}

/// What became of a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use]
pub enum Delta {
    /// The next state is exactly what [`Codec::advance`] makes of the previous one. Nothing was written.
    Unchanged,
    /// The step was written, if only as no bytes at all.
    Changed,
}

/// Turns states into bytes and back. Both ends of a stream must do so alike: the same bytes after the same states give the same
/// state.
///
/// A state says what happened on its tick as well, as a snapshot then does: one may take the place of a step, and whoever reads it
/// must not miss an event.
pub trait Codec {
    type State;

    /// Whether a step is foretold from the two states before it. Only then does `older` ever hold a state.
    const TWO_STEP: bool;

    /// Appends a whole state to `out`.
    fn encode_snapshot(&self, state: &Self::State, out: &mut Vec<u8>) -> Result<(), StreamError>;

    fn decode_snapshot(&self, bytes: &[u8]) -> Result<Self::State, StreamError>;

    /// Appends the step from `previous` to `next` to `out`.
    fn encode_delta(
        &self,
        older: Option<&Self::State>,
        previous: &Self::State,
        next: &Self::State,
        step: Step,
        out: &mut Vec<u8>,
    ) -> Result<Delta, StreamError>;

    fn decode_delta(
        &self,
        older: Option<&Self::State>,
        previous: &Self::State,
        step: Step,
        bytes: &[u8],
    ) -> Result<Self::State, StreamError>;

    /// The state `ticks` later, if nothing happened but that time went on. It cannot fail, and a server or a file may ask for any
    /// number of ticks up to [`u32::MAX`]: what it costs must not grow with them, and the tick of a state must not overflow.
    fn advance(&self, state: &Self::State, ticks: u32) -> Self::State;

    /// A number that tells two states apart. It is compared across machines, so it must not depend on one.
    fn state_hash(&self, state: &Self::State) -> Result<u64, StreamError> {
        let mut bytes = Vec::new();
        self.encode_snapshot(state, &mut bytes)?;
        Ok(hash(&bytes))
    }
}

/// A hash against damage and differing codecs, not against an attacker. Every step of it can be undone, so two inputs of one length
/// that differ within eight neighbouring bytes, counted from a multiple of eight, never have the same.
#[must_use]
pub fn hash(bytes: &[u8]) -> u64 {
    const ODD: u64 = 0x9E37_79B9_7F4A_7C15;
    let (words, rest) = bytes.as_chunks::<8>();
    let mut last = [0u8; 8];
    for (to, from) in last.iter_mut().zip(rest) {
        *to = *from;
    }
    words
        .iter()
        .chain([&last])
        .fold(bytes.len() as u64 ^ ODD, |sum, word| {
            let mixed = (sum ^ u64::from_le_bytes(*word)).wrapping_mul(ODD);
            mixed ^ (mixed >> 32)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hash_tells_every_changed_bit_and_every_length() {
        let bytes: Vec<u8> = (0..37).collect();
        let whole = hash(&bytes);
        for bit in 0..bytes.len() * 8 {
            let mut changed = bytes.clone();
            changed[bit / 8] ^= 1 << (bit % 8);
            assert_ne!(hash(&changed), whole, "bit {bit}");
        }
        for length in 0..bytes.len() {
            assert_ne!(hash(&bytes[..length]), whole, "length {length}");
            assert_ne!(hash(&vec![0; length]), hash(&vec![0; length + 1]));
        }
    }

    #[test]
    fn a_hash_is_the_same_on_every_machine() {
        assert_eq!(hash(b""), hash(&[]));
        assert_eq!(hash(b"delta stream"), 0xC76C_999E_F91D_4845);
    }
}

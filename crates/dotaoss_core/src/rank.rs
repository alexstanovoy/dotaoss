//! The rank a learned ability stands at.

use std::num::NonZeroU8;

/// A rank, from one up. An ability nobody learned has none, so the numbers of its first rank
/// cannot be read for it by mistake.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct Rank(NonZeroU8);

impl Rank {
    /// The rank of an ability at `level`, as a book and the wire count it: zero is unlearned.
    #[must_use]
    pub const fn learned(level: u8) -> Option<Self> {
        match NonZeroU8::new(level) {
            Some(level) => Some(Self(level)),
            None => None,
        }
    }

    /// The level a book and the wire tell it as, from one.
    #[must_use]
    pub const fn level(self) -> u8 {
        self.0.get()
    }

    /// Where its numbers stand in an imported value, from zero.
    #[must_use]
    pub const fn index(self) -> usize {
        self.0.get() as usize - 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unlearned_ability_has_no_rank() {
        assert_eq!(Rank::learned(0), None);
    }

    #[test]
    fn a_rank_counts_levels_from_one_and_values_from_zero() {
        let ranks = [1, 4, u8::MAX].map(|level| Rank::learned(level).expect("a learned level"));
        assert_eq!(ranks.map(Rank::level), [1, 4, u8::MAX]);
        assert_eq!(ranks.map(Rank::index), [0, 3, 254]);
        assert!(ranks.is_sorted());
    }
}

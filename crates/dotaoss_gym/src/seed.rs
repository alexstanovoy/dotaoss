//! The seeding scheme: every random choice of a run is a pure function of one run seed.
//!
//! A run seed fans out by *stream* (games, seats) and *domain* (the match, an opponent draw, a
//! policy's sampling): [`derive_seed`]`(base, stream, domain)` is the SplitMix64 finaliser, a
//! bijection of `u64`, applied to `base ^ domain ^ stream·φ` (φ the odd 64-bit golden ratio). A
//! game's stream is its [`GameId::key`], unique per `(slot, game ordinal)` for up to
//! [`MAX_SLOTS`] slots, so the `n`th game of slot `s` meets the same world and draws in every
//! run with the same seed, whatever ran beside it.
//!
//! Sixty-four bits cannot tell every `(base, stream, domain)` apart. What the scheme does keep:
//!
//! - **One run, one domain: distinct streams never share a seed.** Nor do distinct domains of
//!   one run and stream: each input alone maps to the seed one to one.
//! - **Across streams and domains of one run**, two seeds coincide exactly when
//!   `domain ^ domain' == stream·φ ^ stream'·φ`: for game keys and distinct domains, a 64-bit
//!   accident, as rare as between independent random seeds.
//! - **Neighbours are unrelated**: streams `n` and `n + 1`, consecutive games of a slot and
//!   consecutive run seeds give seeds about half of whose bits differ.
//! - **The base and the domain enter alike**: `derive_seed(base ^ x, stream, domain ^ x)` is
//!   `derive_seed(base, stream, domain)` for every `x`. Runs `b` and `b'` draw each other's
//!   numbers in domains `d` and `d'` whenever `b ^ b' == d ^ d'`. Run seeds are usually small
//!   counters, so keep every two domains' XOR far from small: eight-byte ASCII tags differing in
//!   their last bytes (the high bits of `u64::from_le_bytes`) are; small integers are not (run 0's
//!   domain 3 is run 1's domain 2), nor are tags differing only in their first byte.
//!
//! Recorded runs replay only while the scheme's outputs hold, so its known limits are documented
//! and pinned rather than traded for others.
//!
//! Domains are the caller's: any 64-bit constants apart as above. The gym itself uses none
//! except [`seat_seed`]'s.
//!
//! [`paired_games`] plans evaluations that cancel the side advantage: every opponent meets the
//! evaluated bot on the same seed once from each side, so a seed's world and randomness are
//! shared by both games of the pair and only the sides differ.

use crate::GymError;

/// Upper bound on the slots of one run; also the slot factor of [`GameId::key`].
pub const MAX_SLOTS: usize = 256;
/// Upper bound on planned games of one evaluation.
pub const MAX_PLANS: usize = 1 << 20;

/// Domain of [`seat_seed`].
const SEAT_DOMAIN: u64 = 0x7374_796c_655f_6472;

/// A seed for `stream` in `domain`, derived from `base`: one to one in each argument alone; see
/// the [module docs](self) for what keeps seeds of different arguments apart and what does not.
pub const fn derive_seed(base: u64, stream: u64, domain: u64) -> u64 {
    let mut value = base ^ stream.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ domain;
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

/// One step of SplitMix64: advances `state` and returns the next value.
pub const fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut mixed = *state;
    mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    mixed ^ (mixed >> 31)
}

/// The seed of one seat of a match: what that seat's own randomness (a bot's style, its
/// sampling) starts from. Seats of one match seed never share it; seats of different match seeds
/// share it only by a 64-bit accident, since `(seat + 1)·domain` spreads small seats far apart.
pub const fn seat_seed(match_seed: u64, seat: usize) -> u64 {
    let mut state = match_seed ^ (seat as u64).wrapping_add(1).wrapping_mul(SEAT_DOMAIN);
    splitmix64(&mut state)
}

/// A small counter-based generator: SplitMix64 with a draw count, so its state can be saved
/// and restored exactly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SplitMix64 {
    state: u64,
    draws: u64,
}

/// Rejection rounds [`SplitMix64::below`] tries; each fails with probability below
/// `bound / 2^64`, so running out means the generator is broken, not unlucky.
const MAX_REJECTIONS: u32 = 64;

impl SplitMix64 {
    pub const fn new(seed: u64) -> Self {
        Self {
            state: seed,
            draws: 0,
        }
    }

    /// A generator restored from [`Self::checkpoint`].
    pub const fn from_checkpoint(state: u64, draws: u64) -> Self {
        Self { state, draws }
    }

    /// The state and the draws taken so far.
    pub const fn checkpoint(&self) -> (u64, u64) {
        (self.state, self.draws)
    }

    pub fn next_u64(&mut self) -> Result<u64, GymError> {
        self.draws = self.draws.checked_add(1).ok_or(GymError::CounterOverflow)?;
        Ok(splitmix64(&mut self.state))
    }

    /// An unbiased integer in `0..bound`.
    pub fn below(&mut self, bound: u64) -> Result<u64, GymError> {
        if bound == 0 {
            return Err(GymError::Config("random bound must be positive"));
        }
        let zone = ((1u128 << 64) / u128::from(bound)) * u128::from(bound);
        for _ in 0..MAX_REJECTIONS {
            let value = u128::from(self.next_u64()?);
            if value < zone {
                return Ok((value % u128::from(bound)) as u64);
            }
        }
        panic!("SplitMix64 rejected {MAX_REJECTIONS} draws below {bound}: the generator is broken");
    }
}

/// Which game of which slot: slot `slot` plays games `0, 1, 2, …` one after another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GameId {
    pub slot: usize,
    pub game: u64,
}

impl GameId {
    /// The game's stream for [`derive_seed`]: `game * MAX_SLOTS + slot`, unique per game.
    pub fn key(self) -> Result<u64, GymError> {
        if self.slot >= MAX_SLOTS {
            return Err(GymError::Config("slot must be below MAX_SLOTS"));
        }
        self.game
            .checked_mul(MAX_SLOTS as u64)
            .and_then(|key| key.checked_add(self.slot as u64))
            .ok_or(GymError::CounterOverflow)
    }

    /// The seed of this game in `domain`, from the run seed `base`.
    pub fn seed(self, base: u64, domain: u64) -> Result<u64, GymError> {
        Ok(derive_seed(base, self.key()?, domain))
    }

    /// The slot's next game.
    pub fn next(self) -> Result<Self, GymError> {
        Ok(Self {
            slot: self.slot,
            game: self.game.checked_add(1).ok_or(GymError::CounterOverflow)?,
        })
    }
}

/// One planned game of a paired evaluation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Pairing {
    pub seed: u64,
    /// The opponent's index in the caller's pool.
    pub opponent: usize,
    /// The seat the evaluated bot plays; the opponent plays the other of a two-seat match.
    pub seat: usize,
}

/// Every opponent against the evaluated bot on both sides of every seed in
/// `first_seed..first_seed + seeds`: seed by seed, opponent by opponent, seat 0 then seat 1.
pub fn paired_games(
    first_seed: u64,
    seeds: u64,
    opponents: usize,
) -> Result<impl ExactSizeIterator<Item = Pairing>, GymError> {
    if opponents == 0 || seeds == 0 {
        return Err(GymError::Config("paired games need seeds and opponents"));
    }
    first_seed
        .checked_add(seeds)
        .ok_or(GymError::Config("paired seed range overflows"))?;
    let per_seed = 2 * opponents as u64;
    let games = seeds
        .checked_mul(per_seed)
        .filter(|games| *games <= MAX_PLANS as u64)
        .ok_or(GymError::Config("paired games exceed MAX_PLANS"))?;
    Ok((0..games as usize).map(move |index| {
        let index = index as u64;
        Pairing {
            seed: first_seed + index / per_seed,
            opponent: (index % per_seed / 2) as usize,
            seat: (index % 2) as usize,
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The scheme is a compatibility contract: recorded runs replay only while these hold.
    #[test]
    fn seeds_are_pinned() {
        assert_eq!(derive_seed(1, 2, 3), 0xba56_9499_15dc_f9e9);
        assert_eq!(seat_seed(7, 1), 0xe2a5_9161_b8e1_a627);
        let mut random = SplitMix64::new(42);
        assert_eq!(random.next_u64(), Ok(0xbdd7_3226_2feb_6e95));
        assert_eq!(random.checkpoint().1, 1);
    }

    const PHI: u64 = 0x9e37_79b9_7f4a_7c15;
    /// Domains as callers write them: tags, and the small integers the docs warn about.
    const DOMAINS: [u64; 6] = [
        u64::from_le_bytes(*b"testgame"),
        u64::from_le_bytes(*b"test_bot"),
        u64::from_le_bytes(*b"opponent"),
        0,
        1,
        2,
    ];

    fn distinct(seeds: impl IntoIterator<Item = u64>) -> (usize, usize) {
        let mut seen = std::collections::HashSet::new();
        let mut count = 0;
        for seed in seeds {
            seen.insert(seed);
            count += 1;
        }
        (seen.len(), count)
    }

    /// The fewest and the mean (in thousandths) differing bits between consecutive seeds.
    fn avalanche(seed_of: impl Fn(u64) -> u64) -> (u32, u64) {
        const PAIRS: u64 = 1 << 14;
        let (mut fewest, mut total) = (u64::BITS, 0);
        for index in 0..PAIRS {
            let differing = (seed_of(index) ^ seed_of(index + 1)).count_ones();
            fewest = fewest.min(differing);
            total += u64::from(differing);
        }
        (fewest, total * 1000 / PAIRS)
    }

    #[test]
    fn no_two_streams_or_domains_of_a_run_share_a_seed_over_a_large_sweep() {
        for base in [0, 1, 20_261_113] {
            let seeds = DOMAINS.into_iter().flat_map(|domain| {
                (0..1 << 15).map(move |stream| derive_seed(base, stream, domain))
            });
            let (unique, count) = distinct(seeds);
            assert_eq!(unique, count, "run {base}");
        }
    }

    #[test]
    fn every_game_of_every_slot_has_a_seed_of_its_own_in_each_domain() {
        let seeds = DOMAINS[..3].iter().flat_map(|&domain| {
            (0..MAX_SLOTS).flat_map(move |slot| {
                (0..64).map(move |game| GameId { slot, game }.seed(7, domain).expect("a seed"))
            })
        });
        let (unique, count) = distinct(seeds);
        assert_eq!(unique, count);
    }

    #[test]
    fn neighbouring_streams_games_and_runs_give_unrelated_seeds() {
        let domain = DOMAINS[2];
        let streams = avalanche(|stream| derive_seed(7, stream, domain));
        let games = avalanche(|game| GameId { slot: 3, game }.seed(7, domain).expect("a seed"));
        let runs = avalanche(|base| derive_seed(base, 3, domain));
        let seats = avalanche(|seat| seat_seed(7, seat as usize));
        for (fewest, mean) in [streams, games, runs, seats] {
            // Independent seeds differ in 32 bits on average; 16 standard errors of slack.
            assert!((31_500..=32_500).contains(&mean), "mean {mean}/1000 bits");
            assert!(fewest >= 8, "only {fewest} bits apart");
        }
    }

    #[test]
    fn seats_of_consecutive_matches_never_share_a_seat_seed() {
        let seeds = (0..1 << 12).flat_map(|seed| {
            (0..dotaoss_proto::limits::MAX_SEATS).map(move |seat| seat_seed(seed, seat))
        });
        let (unique, count) = distinct(seeds);
        assert_eq!(unique, count);
    }

    /// The documented limits, pinned so a change of scheme is a deliberate one.
    #[test]
    fn base_and_domain_enter_alike_so_runs_apart_by_two_domains_xor_share_seeds() {
        for stream in [0, 1, 515] {
            let x = 0x1234_5678_9abc_def0;
            assert_eq!(
                derive_seed(9 ^ x, stream, DOMAINS[0] ^ x),
                derive_seed(9, stream, DOMAINS[0])
            );
            // Small integer domains beside small run seeds: run 0's domain 3 is run 1's domain 2.
            assert_eq!(derive_seed(0, stream, 3), derive_seed(1, stream, 2));
        }
        // Different streams and domains of one run meet exactly where the docs say.
        let (stream, other): (u64, u64) = (4, 5);
        let domain = DOMAINS[1];
        let meeting = domain ^ stream.wrapping_mul(PHI) ^ other.wrapping_mul(PHI);
        assert_eq!(
            derive_seed(9, stream, domain),
            derive_seed(9, other, meeting)
        );
    }

    #[test]
    fn below_stays_below_its_bound_and_refuses_zero() {
        let mut random = SplitMix64::new(9);
        for bound in [1, 2, 3, 1_000_000_007, u64::MAX] {
            assert!(random.below(bound).expect("a draw") < bound);
        }
        assert_eq!(
            random.below(0),
            Err(GymError::Config("random bound must be positive"))
        );
    }

    #[test]
    fn game_keys_are_unique_per_slot_and_game_and_bounded() {
        let a = GameId { slot: 3, game: 1 }.key().expect("a key");
        let b = GameId { slot: 4, game: 1 }.key().expect("a key");
        let c = GameId { slot: 3, game: 2 }.key().expect("a key");
        assert_eq!((a, b, c), (259, 260, 515));
        assert_eq!(
            GameId {
                slot: MAX_SLOTS,
                game: 0
            }
            .key(),
            Err(GymError::Config("slot must be below MAX_SLOTS"))
        );
        assert_eq!(
            GameId {
                slot: 0,
                game: u64::MAX
            }
            .next(),
            Err(GymError::CounterOverflow)
        );
    }

    #[test]
    fn paired_games_meet_every_opponent_from_both_sides_of_every_seed() {
        let games: Vec<_> = paired_games(10, 2, 2).expect("a plan").collect();
        let expected: Vec<_> = [
            (10, 0, 0),
            (10, 0, 1),
            (10, 1, 0),
            (10, 1, 1),
            (11, 0, 0),
            (11, 0, 1),
            (11, 1, 0),
            (11, 1, 1),
        ]
        .into_iter()
        .map(|(seed, opponent, seat)| Pairing {
            seed,
            opponent,
            seat,
        })
        .collect();
        assert_eq!(games, expected);
        assert!(paired_games(u64::MAX, 1, 1).is_err());
        assert!(paired_games(0, MAX_PLANS as u64, 1).is_err());
    }
}

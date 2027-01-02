//! Positional hero pools for drawing balanced or curriculum match lineups from a seed.

use core::str::FromStr;

use dotaoss_proto::{HeroId, Pick, SlotId, Team};

use crate::{GymError, SplitMix64};

/// Upper bound on positions per side in a [`HeroPool`].
pub const MAX_POOL_POSITIONS: usize = 5;

/// Candidate heroes grouped by position (`1..=5`), parsed from slash-separated comma lists such as
/// `"juggernaut,luna/lina,sniper"` or `"npc_dota_hero_pudge,shadow_fiend"`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeroPool {
    positions: Vec<Vec<HeroId>>,
}

impl HeroPool {
    /// Builds a pool directly from per-position candidate lists (`1..=5` non-empty positions).
    pub fn new(positions: Vec<Vec<HeroId>>) -> Result<Self, GymError> {
        if positions.is_empty() || positions.len() > MAX_POOL_POSITIONS {
            return Err(GymError::Config(
                "hero pool requires 1..=5 slash-separated positions",
            ));
        }
        for candidates in &positions {
            if candidates.is_empty() {
                return Err(GymError::Config(
                    "every hero pool position requires at least one hero",
                ));
            }
        }
        Ok(Self { positions })
    }

    /// Number of positions per side in this pool (`1..=5`).
    #[must_use]
    pub fn positions(&self) -> usize {
        self.positions.len()
    }

    /// Candidate heroes for each position.
    #[must_use]
    pub fn candidates(&self) -> &[Vec<HeroId>] {
        &self.positions
    }

    /// Draws one lineup for Radiant and one for Dire deterministically from `seed`.
    ///
    /// Radiant receives slots `0..n` and Dire receives slots `5..5 + n` (for `n = positions()`).
    /// Within a match, draws avoid repeating an already-picked hero on the same side first, and
    /// across both sides whenever another candidate in that position remains; if all candidates in
    /// a position are already taken (for example a single-hero pool), the position draws from its
    /// full candidate list so drawing never fails.
    #[must_use]
    pub fn draw(&self, seed: u64) -> Vec<Pick> {
        let mut rng = SplitMix64::new(seed);
        let n = self.positions.len();
        let mut picks = Vec::with_capacity(n * 2);
        let mut radiant_used = Vec::with_capacity(n);
        let mut dire_used = Vec::with_capacity(n);

        for (index, candidates) in self.positions.iter().enumerate() {
            let hero = pick_candidate(&mut rng, candidates, &radiant_used, &[]);
            radiant_used.push(hero);
            picks.push(Pick {
                slot: SlotId::new(index as u8).expect("position below 5"),
                team: Team::Radiant,
                hero,
            });
        }
        for (index, candidates) in self.positions.iter().enumerate() {
            let hero = pick_candidate(&mut rng, candidates, &dire_used, &radiant_used);
            dire_used.push(hero);
            picks.push(Pick {
                slot: SlotId::new((5 + index) as u8).expect("dire slot below 10"),
                team: Team::Dire,
                hero,
            });
        }
        picks
    }
}

fn pick_candidate(
    rng: &mut SplitMix64,
    candidates: &[HeroId],
    same_side: &[HeroId],
    other_side: &[HeroId],
) -> HeroId {
    let pick_from = |rng: &mut SplitMix64, pool: &[HeroId]| -> HeroId {
        let idx = rng
            .below(pool.len() as u64)
            .expect("candidate pool is non-empty") as usize;
        pool[idx]
    };

    let mut fresh_all: Vec<HeroId> = candidates
        .iter()
        .copied()
        .filter(|hero| !same_side.contains(hero) && !other_side.contains(hero))
        .collect();
    if !fresh_all.is_empty() {
        return pick_from(rng, &fresh_all);
    }
    fresh_all.clear();
    fresh_all.extend(
        candidates
            .iter()
            .copied()
            .filter(|hero| !same_side.contains(hero)),
    );
    if !fresh_all.is_empty() {
        return pick_from(rng, &fresh_all);
    }
    pick_from(rng, candidates)
}

fn parse_hero(raw: &str) -> Option<HeroId> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(id) = dotaoss_core::hero_by_key(trimmed) {
        return Some(id);
    }
    let lowered = trimmed.to_ascii_lowercase();
    if let Some(id) = dotaoss_core::hero_by_key(&lowered) {
        return Some(id);
    }
    if !lowered.starts_with("npc_dota_hero_") {
        let prefixed = format!("npc_dota_hero_{lowered}");
        if let Some(id) = dotaoss_core::hero_by_key(&prefixed) {
            return Some(id);
        }
    }
    None
}

impl FromStr for HeroPool {
    type Err = GymError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Err(GymError::Config("hero pool must not be empty"));
        }
        let mut positions = Vec::new();
        for part in trimmed.split('/') {
            let mut candidates = Vec::new();
            for entry in part.split(',') {
                let hero =
                    parse_hero(entry).ok_or(GymError::Config("unknown hero name in hero pool"))?;
                if !candidates.contains(&hero) {
                    candidates.push(hero);
                }
            }
            if candidates.is_empty() {
                return Err(GymError::Config(
                    "every hero pool position requires at least one hero",
                ));
            }
            positions.push(candidates);
        }
        Self::new(positions)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hero_pool_parses_short_and_prefixed_keys_and_draws_deterministically() {
        let pool: HeroPool = "juggernaut,luna/npc_dota_hero_lina,sniper"
            .parse()
            .expect("valid pool");
        assert_eq!(pool.positions(), 2);
        let first = pool.draw(99);
        let second = pool.draw(99);
        assert_eq!(first, second);
        assert_eq!(first.len(), 4);
        assert_eq!(first[0].slot, SlotId::of::<0>());
        assert_eq!(first[0].team, Team::Radiant);
        assert_eq!(first[1].slot, SlotId::of::<1>());
        assert_eq!(first[1].team, Team::Radiant);
        assert_eq!(first[2].slot, SlotId::of::<5>());
        assert_eq!(first[2].team, Team::Dire);
        assert_eq!(first[3].slot, SlotId::of::<6>());
        assert_eq!(first[3].team, Team::Dire);
        // With 2 distinct heroes per position, Dire avoids mirroring Radiant's hero.
        assert_ne!(first[0].hero, first[2].hero);
        assert_ne!(first[1].hero, first[3].hero);
    }

    #[test]
    fn single_hero_pool_allows_mirror_matchup_and_rejects_bad_specs() {
        let mirror: HeroPool = "nevermore".parse().expect("single hero");
        let picks = mirror.draw(7);
        assert_eq!(picks.len(), 2);
        assert_eq!(picks[0].hero, HeroId::SHADOW_FIEND);
        assert_eq!(picks[1].hero, HeroId::SHADOW_FIEND);

        let prefixed: HeroPool = "npc_dota_hero_nevermore".parse().expect("prefixed hero");
        assert_eq!(prefixed.draw(7), picks);

        assert!("".parse::<HeroPool>().is_err());
        assert!("axe/".parse::<HeroPool>().is_err());
        assert!("not_a_real_hero".parse::<HeroPool>().is_err());
        assert!(
            "axe/lina/sven/pudge/luna/viper"
                .parse::<HeroPool>()
                .is_err()
        );
    }
}

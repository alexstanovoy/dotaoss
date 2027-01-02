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
    /// Within each side, draws maximize distinct heroes across all positions (guaranteeing zero
    /// same-side duplicates whenever any duplicate-free assignment exists). As a secondary
    /// preference, Dire avoids heroes already picked by Radiant whenever that does not reduce
    /// same-side distinctness. If a position has no unused candidate left (for example a
    /// single-hero pool), it falls back to its full candidate list so drawing never fails.
    #[must_use]
    pub fn draw(&self, seed: u64) -> Vec<Pick> {
        let mut rng = SplitMix64::new(seed);
        let n = self.positions.len();
        let mut picks = Vec::with_capacity(n * 2);
        let mut radiant_used = Vec::with_capacity(n);
        let mut dire_used = Vec::with_capacity(n);

        for (index, candidates) in self.positions.iter().enumerate() {
            let hero = pick_candidate(
                &mut rng,
                candidates,
                &self.positions[index + 1..],
                &radiant_used,
                &[],
            );
            radiant_used.push(hero);
            picks.push(Pick {
                slot: SlotId::new(index as u8).expect("position below 5"),
                team: Team::Radiant,
                hero,
            });
        }
        for (index, candidates) in self.positions.iter().enumerate() {
            let hero = pick_candidate(
                &mut rng,
                candidates,
                &self.positions[index + 1..],
                &dire_used,
                &radiant_used,
            );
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

/// Maximum number of distinct heroes that can be matched to `remaining` positions
/// (`len <= MAX_POOL_POSITIONS`) without using any hero in `forbidden`.
fn max_matching(remaining: &[Vec<HeroId>], forbidden: &[HeroId]) -> usize {
    let k = remaining.len();
    if k == 0 {
        return 0;
    }
    // Each position only needs at most `k` distinct non-forbidden candidates: any matching of
    // the other `k - 1` positions leaves at least one of those `k` free.
    let mut adj: [Vec<HeroId>; MAX_POOL_POSITIONS] = Default::default();
    for (slot, candidates) in remaining.iter().enumerate() {
        for &hero in candidates {
            if !forbidden.contains(&hero) && !adj[slot].contains(&hero) {
                adj[slot].push(hero);
                if adj[slot].len() == k {
                    break;
                }
            }
        }
    }
    let mut assigned: Vec<(HeroId, usize)> = Vec::with_capacity(k);
    fn augment(
        u: usize,
        adj: &[Vec<HeroId>; MAX_POOL_POSITIONS],
        assigned: &mut Vec<(HeroId, usize)>,
        visited: &mut [bool; MAX_POOL_POSITIONS],
    ) -> bool {
        if visited[u] {
            return false;
        }
        visited[u] = true;
        for &hero in &adj[u] {
            if let Some(pos) = assigned.iter().position(|&(h, _)| h == hero) {
                let prev = assigned[pos].1;
                if augment(prev, adj, assigned, visited) {
                    assigned[pos].1 = u;
                    return true;
                }
            } else {
                assigned.push((hero, u));
                return true;
            }
        }
        false
    }
    let mut matched = 0;
    for u in 0..k {
        let mut visited = [false; MAX_POOL_POSITIONS];
        if augment(u, &adj, &mut assigned, &mut visited) {
            matched += 1;
        }
    }
    matched
}

fn pick_candidate(
    rng: &mut SplitMix64,
    candidates: &[HeroId],
    remaining: &[Vec<HeroId>],
    same_side: &[HeroId],
    other_side: &[HeroId],
) -> HeroId {
    let pick_from = |rng: &mut SplitMix64, pool: &[HeroId]| -> HeroId {
        let idx = rng
            .below(pool.len() as u64)
            .expect("candidate pool is non-empty") as usize;
        pool[idx]
    };

    let fresh_same: Vec<HeroId> = candidates
        .iter()
        .copied()
        .filter(|hero| !same_side.contains(hero))
        .collect();

    if fresh_same.is_empty() {
        let fresh_other: Vec<HeroId> = candidates
            .iter()
            .copied()
            .filter(|hero| !other_side.contains(hero))
            .collect();
        return if !fresh_other.is_empty() {
            pick_from(rng, &fresh_other)
        } else {
            pick_from(rng, candidates)
        };
    }

    // Primary goal: preserve maximum same-side distinctness across all remaining positions.
    let mut best_same_score = 0usize;
    let mut best_same = Vec::with_capacity(fresh_same.len());
    let mut used = Vec::with_capacity(same_side.len() + 1);
    for &hero in &fresh_same {
        used.clear();
        used.extend_from_slice(same_side);
        used.push(hero);
        let score = max_matching(remaining, &used);
        if best_same.is_empty() || score > best_same_score {
            best_same_score = score;
            best_same.clear();
            best_same.push(hero);
        } else if score == best_same_score {
            best_same.push(hero);
        }
    }

    if other_side.is_empty() {
        return pick_from(rng, &best_same);
    }

    // Secondary goal: avoid repeating opposing-side heroes without sacrificing same-side distinctness.
    let mut best_other_score = 0usize;
    let mut best_other = Vec::with_capacity(best_same.len());
    let mut both = Vec::with_capacity(same_side.len() + other_side.len() + 1);
    for &hero in &best_same {
        if other_side.contains(&hero) {
            continue;
        }
        both.clear();
        both.extend_from_slice(same_side);
        both.extend_from_slice(other_side);
        both.push(hero);
        let score = max_matching(remaining, &both);
        if best_other.is_empty() || score > best_other_score {
            best_other_score = score;
            best_other.clear();
            best_other.push(hero);
        } else if score == best_other_score {
            best_other.push(hero);
        }
    }
    if !best_other.is_empty() {
        return pick_from(rng, &best_other);
    }
    pick_from(rng, &best_same)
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

    #[test]
    fn hero_pool_avoids_same_side_duplicates_when_valid_distinct_lineup_exists() {
        let pool: HeroPool = "pudge,lina/pudge".parse().expect("valid pool");
        for seed in 0..1_000 {
            let picks = pool.draw(seed);
            assert_ne!(
                picks[0].hero, picks[1].hero,
                "Radiant repeated a hero on seed {seed}: {picks:?}"
            );
            assert_ne!(
                picks[2].hero, picks[3].hero,
                "Dire repeated a hero on seed {seed}: {picks:?}"
            );
        }

        // Tighter 3-position Hall constraint: only axe -> lina -> pudge is duplicate-free.
        let hall: HeroPool = "pudge,lina,axe/pudge,lina/pudge"
            .parse()
            .expect("valid Hall pool");
        for seed in 0..200 {
            let picks = hall.draw(seed);
            assert_eq!(
                [picks[0].hero, picks[1].hero, picks[2].hero],
                [HeroId::AXE, HeroId::LINA, HeroId::PUDGE],
                "Radiant failed to find unique matching on seed {seed}"
            );
            assert_eq!(
                [picks[3].hero, picks[4].hero, picks[5].hero],
                [HeroId::AXE, HeroId::LINA, HeroId::PUDGE],
                "Dire failed to find unique matching on seed {seed}"
            );
        }
    }
}

//! Everything one gym match is built from.

use dotaoss_core::{Catalogue, DOTA_ID};
use dotaoss_proto::{Cheat, MapId, MatchRules, Pick, RulePreset};
use dotaoss_world::{EconomyEvent, OrderDelay, SpawnModifier};

/// Solo Mid training limit: 30 seconds of pregame and 20 minutes after the horn.
pub const SOLO_MID_TRAINING_TICK_CAP: u32 = dotaoss_core::SOLO_MID_TICK_CAP;
/// Full-map training limit: 90 seconds of pregame and 90 minutes after the horn.
pub const FULL_MAP_TRAINING_TICK_CAP: u32 =
    dotaoss_core::rules::DOTA_PREGAME_TICKS + 90 * 60 * dotaoss_core::rules::TICKS_PER_SECOND;

/// Upper bound on [`MatchSpec::tick_limit`]: about 38 hours of play at 30 ticks a second.
pub const MAX_TICK_LIMIT: u32 = 1 << 22;
/// Upper bound on [`MatchSpec::setup`].
pub const MAX_SETUP_CHEATS: usize = 64;
/// Upper bound on [`MatchSpec::death_limit_override`].
pub const MAX_DEATH_LIMIT_OVERRIDE: u16 = dotaoss_world::MAX_DEATH_LIMIT_OVERRIDE;

/// A cheat order the gym gives from `seat` before the first decision, as a scenario's setup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SetupCheat {
    pub seat: usize,
    pub cheat: Cheat,
}

/// One match: map, seats, rules and setup. Heroes, map and limits are all parameters.
///
/// The match's identity and every random draw of the simulation come from `seed` alone: two
/// matches of one spec play out identically under the same orders. That makes a gym match's
/// randomness a public function of its seed, which is what training and evaluation want and
/// what a served match must never do (a server keeps its key secret).
#[derive(Clone, Debug)]
pub struct MatchSpec {
    pub seed: u64,
    pub map: MapId,
    /// Every seat in slot order: its slot, side and hero.
    pub picks: Vec<Pick>,
    /// How late orders take effect: none, one for every seat, or one per seat in slot order.
    pub order_delays: Vec<OrderDelay>,
    /// Match rules layered on top of the map geometry (default for the map by [`MatchSpec::new`]).
    pub rules: MatchRules,
    /// The items the match plays with.
    pub catalogue: Catalogue,
    /// Structures take damage but never fall.
    pub immortal_structures: bool,
    /// Heroes take damage but never die.
    pub immortal_heroes: bool,
    /// Whether neutral item crafting and Madstone are enabled. Defaults to the server's
    /// default for the map and preset ([`dotaoss_world::MatchConfig::default_neutral_items`]).
    pub neutral_items: bool,
    /// Optional custom death limit overriding the map's default death cap (`1..=1000`).
    /// When `None`, the map's default death limit applies.
    pub death_limit_override: Option<u16>,
    /// Optional fixed hero respawn duration in ticks (`1..=MAX_TICK_LIMIT`), overriding the
    /// level-based respawn formula and any map default. When `None`, standard respawn timing
    /// applies.
    pub fixed_respawn_override: Option<u32>,
    /// Trusted setup: modifiers put on the units their selectors name as they stand up.
    pub spawn_modifiers: Vec<SpawnModifier>,
    /// Trusted setup: gold and items handed to seats at their ticks.
    pub economy_events: Vec<EconomyEvent>,
    /// A scenario through cheat orders, applied before the first decision. Any cheat turns the
    /// match into a cheat lobby, which every seat is told in its `MatchStart`.
    pub setup: Vec<SetupCheat>,
    /// The match takes cheat orders though its setup holds none: its holder changes it from
    /// outside as it runs. A cheat lobby either way, which every seat is told in its
    /// `MatchStart`.
    pub cheats: bool,
    /// Training cutoff in simulation ticks (`1..=MAX_TICK_LIMIT`). A native outcome on
    /// that tick takes precedence. `None` runs until the match ends under its own rules.
    pub tick_limit: Option<u32>,
    /// Keep dotaoss_replay's match metadata (per-minute samples, kills, purchases, structures),
    /// returned by [`Game::finish`](crate::Game::finish). It records the whole map every tick,
    /// so it costs simulation time: for evaluation, not for training.
    pub record_meta: bool,
    /// Keep the authoritative replay tape (`ReplayRecord` frames) for
    /// [`Match::record`](crate::Match::record). Only `Privileged` matches may enable this; it
    /// records the whole map every tick, so it costs simulation time. Leaving `record_replay`
    /// enabled without attaching [`Match::record`](crate::Match::record) buffers tick records in
    /// memory for the entire match.
    pub record_replay: bool,
}

impl MatchSpec {
    /// A match on `map` with `picks`, the map's plain default rules, the full catalogue,
    /// no order delay, no setup and no metadata.
    pub fn new(
        map: MapId,
        picks: Vec<Pick>,
        seed: u64,
        tick_limit: impl Into<Option<u32>>,
    ) -> Self {
        Self::with_preset(map, RulePreset::Default, picks, seed, tick_limit)
    }

    /// A match on `map` with a named rule `preset`.
    pub fn with_preset(
        map: MapId,
        preset: RulePreset,
        picks: Vec<Pick>,
        seed: u64,
        tick_limit: impl Into<Option<u32>>,
    ) -> Self {
        Self {
            seed,
            map,
            picks,
            order_delays: Vec::new(),
            rules: dotaoss_core::rules_for(map, preset),
            catalogue: Catalogue::FULL,
            immortal_structures: false,
            immortal_heroes: false,
            neutral_items: dotaoss_world::MatchConfig::default_neutral_items(map, preset),
            death_limit_override: None,
            fixed_respawn_override: None,
            spawn_modifiers: Vec::new(),
            economy_events: Vec::new(),
            setup: Vec::new(),
            cheats: false,
            tick_limit: tick_limit.into(),
            record_meta: false,
            record_replay: false,
        }
    }

    /// A Solo Mid match on the full Dota map (`dota` + `solo_mid` preset).
    pub fn solo_mid(picks: Vec<Pick>, seed: u64, tick_limit: impl Into<Option<u32>>) -> Self {
        Self::with_preset(DOTA_ID, RulePreset::SoloMid, picks, seed, tick_limit)
    }

    /// A training match with the default cutoff for its map and preset. Solo Mid gets
    /// 20 minutes and default Dota gets 90 minutes after the horn. Other modes have no
    /// default cutoff.
    pub fn training(map: MapId, preset: RulePreset, picks: Vec<Pick>, seed: u64) -> Self {
        let tick_limit = match (map, preset) {
            (DOTA_ID, RulePreset::SoloMid) => Some(SOLO_MID_TRAINING_TICK_CAP),
            (DOTA_ID, RulePreset::Default | RulePreset::CaptainsMode) => {
                Some(FULL_MAP_TRAINING_TICK_CAP)
            }
            _ => None,
        };
        Self::with_preset(map, preset, picks, seed, tick_limit)
    }

    /// Returns a copy of this match spec with Radiant and Dire swapped across all picks under
    /// the same seed. Applying `mirrored` twice restores the original picks.
    #[must_use]
    pub fn mirrored(&self) -> Self {
        let mut mirrored = self.clone();
        for pick in &mut mirrored.picks {
            pick.team = match pick.team {
                dotaoss_proto::Team::Radiant => dotaoss_proto::Team::Dire,
                dotaoss_proto::Team::Dire => dotaoss_proto::Team::Radiant,
                other => other,
            };
        }
        mirrored
    }

    /// The largest delay any seat's order can take, in ticks.
    pub(crate) fn longest_delay(&self) -> u32 {
        self.order_delays
            .iter()
            .map(|delay| delay.base.saturating_add(delay.jitter))
            .max()
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dotaoss_proto::{HeroId, SlotId, Team};

    #[test]
    fn mirrored_swaps_sides_under_same_seed_and_is_an_involution() {
        let picks = vec![
            Pick {
                slot: SlotId::of::<0>(),
                team: Team::Radiant,
                hero: HeroId::PUDGE,
            },
            Pick {
                slot: SlotId::of::<5>(),
                team: Team::Dire,
                hero: HeroId::SHADOW_FIEND,
            },
        ];
        let spec = MatchSpec::solo_mid(picks, 42, 600);
        let swapped = spec.mirrored();
        assert_eq!(swapped.seed, spec.seed);
        assert_eq!(swapped.picks[0].team, Team::Dire);
        assert_eq!(swapped.picks[0].hero, HeroId::PUDGE);
        assert_eq!(swapped.picks[1].team, Team::Radiant);
        assert_eq!(swapped.picks[1].hero, HeroId::SHADOW_FIEND);
        assert_eq!(swapped.mirrored().picks, spec.picks);
    }
}

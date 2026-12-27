//! Protocol-only neutral item staging helpers backed by [`dotaoss_proto::Cheat::EquipNeutral`].

use dotaoss_proto::{Cheat, HeroId, ItemId};

use crate::actor::{ActorCmd, SeatHandle};
use crate::{ARENA_EAST, ARENA_WEST, IntoItem, SeatSpec, TestServer};

/// Returns the 1-based crafting tier (`1..=4`) in which `artifact` can be drawn, if any.
#[must_use]
pub fn neutral_tier_of(artifact: impl IntoItem) -> Option<u8> {
    dotaoss_core::neutral_artifact_tier(artifact.resolve_item())
}

impl<'a> ActorCmd<'a> {
    /// Directly equips neutral `artifact` (and optional `enchantment`, defaulting to the tier's
    /// first enchantment) at `tier` (`1..=4`) via [`Cheat::EquipNeutral`], optionally applying
    /// the Dormant Curio potency boost (`curio_boost`).
    ///
    /// Requires `.neutral_items(true)` on the match (enabled by [`TestServer::arena`] and
    /// `arena_defaults`). Does not jump the game clock or require RNG key search.
    #[track_caller]
    pub fn equip_neutral(
        self,
        tier: u8,
        artifact: impl IntoItem,
        enchantment: Option<ItemId>,
        curio_boost: bool,
    ) -> Self {
        let enchantment = enchantment.map(|item| dotaoss_proto::NeutralEnchantmentView {
            item,
            level: dotaoss_core::neutral_enchantment_level(tier, item).unwrap_or(1),
        });
        self.cheat(Cheat::EquipNeutral {
            tier: Some(dotaoss_proto::CheatNeutralTier::new(tier).expect("neutral tier in 1..=4")),
            artifact: Some(artifact.resolve_item()),
            enchantment,
            curio_boost,
        })
    }
}

/// Starts an arena duel with Radiant equipped with `artifact` (+ optional `enchantment`) at
/// `tier` (`1..=4`) via [`Cheat::EquipNeutral`], optionally with Dormant Curio potency boost.
#[track_caller]
#[must_use]
pub fn neutral_duel_with(
    kits: &'static dotaoss_sim::KitCalls,
    radiant_hero: HeroId,
    dire_hero: HeroId,
    tier: u8,
    artifact: impl IntoItem,
    enchantment: Option<ItemId>,
    with_dormant_curio: bool,
) -> (TestServer, [SeatHandle; 2]) {
    let rad = if with_dormant_curio {
        SeatSpec::radiant(radiant_hero)
            .at(ARENA_WEST)
            .neutral_curio(tier, artifact, enchantment)
    } else {
        SeatSpec::radiant(radiant_hero)
            .at(ARENA_WEST)
            .neutral(tier, artifact, enchantment)
    };
    TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .neutral_items(true)
        .at_game_time(0)
        .seed(7)
        .seats([rad, SeatSpec::dire(dire_hero).at(ARENA_EAST)])
        .build_with(kits)
}

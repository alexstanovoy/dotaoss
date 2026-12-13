//! Pure rules for Dota 7.42 neutral item crafting and Madstone.

use dotaoss_proto::{
    Attribute, ItemId, MAX_NEUTRAL_ARTIFACTS, MAX_NEUTRAL_ENCHANTMENTS, NeutralEnchantmentView,
    RejectReason,
};

use crate::camp::CampKind;
use crate::neutral_item_data::NEUTRAL_CRAFTING;
use crate::rules::MatchSchedule;

/// An artifact's resolved item id and draw weight in its pool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NeutralArtifact {
    pub item: ItemId,
    pub weight: u32,
}

impl NeutralArtifact {
    pub const fn of(item: ItemId, weight: u32) -> Self {
        Self { item, weight }
    }
}

/// A group drawn independently of the other artifact pools of the tier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NeutralArtifactPool {
    pub draws: u8,
    pub artifacts: &'static [NeutralArtifact],
}

/// The individual enchantment level offered at a tier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NeutralEnchantment {
    pub item: ItemId,
    pub level: u8,
}

impl NeutralEnchantment {
    pub const fn of(item: ItemId, level: u8) -> Self {
        Self { item, level }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NeutralEnchantments {
    pub global: &'static [NeutralEnchantment],
    pub strength: &'static [NeutralEnchantment],
    pub agility: &'static [NeutralEnchantment],
    pub intelligence: &'static [NeutralEnchantment],
    pub universal: &'static [NeutralEnchantment],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NeutralTier {
    pub start_seconds: u32,
    pub craft_cost: u16,
    pub recraft_increment: Option<u16>,
    pub xp_bonus: u32,
    pub artifact_options: u8,
    pub enchantment_options: u8,
    pub artifact_pools: &'static [NeutralArtifactPool],
    pub enchantments: NeutralEnchantments,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MadstoneAward {
    pub primary: u8,
    pub secondary: u8,
}

impl MadstoneAward {
    pub const fn of(primary: u8, secondary: u8) -> Self {
        Self { primary, secondary }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MadstoneBundle {
    pub lifetime_seconds: u32,
    pub normal: &'static [MadstoneAward],
    pub turbo: &'static [MadstoneAward],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NeutralCrafting {
    pub unlimited_after_seconds: u32,
    pub tiers: &'static [NeutralTier],
    pub bundle: MadstoneBundle,
}

/// One seat's deterministic neutral crafting offer for a tier, stored inline without heap
/// allocation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NeutralOffer {
    pub tier: u8,
    pub artifacts: [ItemId; MAX_NEUTRAL_ARTIFACTS],
    pub artifact_count: u8,
    pub enchantments: [NeutralEnchantmentView; MAX_NEUTRAL_ENCHANTMENTS],
    pub enchantment_count: u8,
}

impl NeutralOffer {
    pub const EMPTY: Self = Self {
        tier: 0,
        artifacts: [ItemId(0); MAX_NEUTRAL_ARTIFACTS],
        artifact_count: 0,
        enchantments: [NeutralEnchantmentView {
            item: ItemId(0),
            level: 0,
        }; MAX_NEUTRAL_ENCHANTMENTS],
        enchantment_count: 0,
    };

    pub fn artifacts(&self) -> &[ItemId] {
        &self.artifacts[..usize::from(self.artifact_count).min(MAX_NEUTRAL_ARTIFACTS)]
    }

    pub fn enchantments(&self) -> &[NeutralEnchantmentView] {
        &self.enchantments[..usize::from(self.enchantment_count).min(MAX_NEUTRAL_ENCHANTMENTS)]
    }

    pub fn artifact(&self, index: u8) -> Option<ItemId> {
        self.artifacts().get(usize::from(index)).copied()
    }

    pub fn enchantment(&self, index: u8) -> Option<NeutralEnchantmentView> {
        self.enchantments().get(usize::from(index)).copied()
    }
}

/// Whole seconds of match time past the horn, or `None` during pregame.
pub fn neutral_game_seconds(clock_tick: u32, schedule: impl Into<MatchSchedule>) -> Option<u32> {
    let schedule = schedule.into();
    if clock_tick < schedule.horn().index() {
        return None;
    }
    Some((clock_tick - schedule.horn().index()) / u32::from(schedule.tick_rate().per_second()))
}

/// Number of neutral tiers unlocked at `game_seconds` (`0` during pregame, up to `tiers.len()`).
pub const fn unlocked_neutral_tiers(game_seconds: Option<u32>) -> u8 {
    let Some(seconds) = game_seconds else {
        return 0;
    };
    let mut unlocked = 0u8;
    let mut at = 0;
    while at < NEUTRAL_CRAFTING.tiers.len() {
        if seconds >= NEUTRAL_CRAFTING.tiers[at].start_seconds {
            unlocked += 1;
        }
        at += 1;
    }
    unlocked
}

/// Whether 1-based `tier` (`1..=tiers.len()`) is unlocked at `game_seconds`.
pub const fn neutral_tier_unlocked(tier: u8, game_seconds: Option<u32>) -> bool {
    let Some(seconds) = game_seconds else {
        return false;
    };
    if tier == 0 || tier as usize > NEUTRAL_CRAFTING.tiers.len() {
        return false;
    }
    seconds >= NEUTRAL_CRAFTING.tiers[(tier - 1) as usize].start_seconds
}

/// The 1-based tier a seat with `crafted_tier` (`0..=4`) crafts next: the next tier up, or the
/// top tier again when it allows recrafting.
pub const fn next_neutral_tier(crafted_tier: u8) -> Option<u8> {
    let total = NEUTRAL_CRAFTING.tiers.len() as u8;
    if crafted_tier < total {
        return Some(crafted_tier + 1);
    }
    if crafted_tier == total
        && total > 0
        && NEUTRAL_CRAFTING.tiers[(total - 1) as usize]
            .recraft_increment
            .is_some()
    {
        return Some(total);
    }
    None
}

/// Madstone required for the next craft given `crafted_tier` (`0..=4`) and completed top-tier
/// `recrafts`.
pub const fn neutral_craft_cost(crafted_tier: u8, recrafts: u16) -> Option<u16> {
    let total = NEUTRAL_CRAFTING.tiers.len() as u8;
    if crafted_tier < total {
        return Some(NEUTRAL_CRAFTING.tiers[crafted_tier as usize].craft_cost);
    }
    if crafted_tier == total && total > 0 {
        let top = &NEUTRAL_CRAFTING.tiers[(total - 1) as usize];
        if let Some(increment) = top.recraft_increment {
            let steps = recrafts.saturating_add(1);
            return Some(
                top.craft_cost
                    .saturating_add(steps.saturating_mul(increment)),
            );
        }
    }
    None
}

/// Maximum Madstone a seat may hold from camp clears at `game_seconds`: the sum of craft costs of
/// unlocked tiers not yet crafted, or `None` once `unlimited_after_seconds` is reached.
pub const fn madstone_cap(crafted_tier: u8, game_seconds: Option<u32>) -> Option<u16> {
    let Some(seconds) = game_seconds else {
        return Some(0);
    };
    if seconds >= NEUTRAL_CRAFTING.unlimited_after_seconds {
        return None;
    }
    let mut cap = 0u16;
    let mut at = crafted_tier as usize;
    while at < NEUTRAL_CRAFTING.tiers.len() {
        if seconds >= NEUTRAL_CRAFTING.tiers[at].start_seconds {
            cap = cap.saturating_add(NEUTRAL_CRAFTING.tiers[at].craft_cost);
        }
        at += 1;
    }
    Some(cap)
}

/// Madstone awarded when clearing a camp of `kind` in a normal match.
///
/// Small and medium camps drop the first bundle, large camps the second,
/// and ancient camps the third.
pub const fn camp_madstone_award(kind: CampKind) -> MadstoneAward {
    let index = match kind {
        CampKind::Small | CampKind::Medium => 0,
        CampKind::Large => 1,
        CampKind::Ancient => 2,
    };
    NEUTRAL_CRAFTING.bundle.normal[index]
}

/// Whether `item` appears as any neutral artifact or neutral enchantment in Dota 7.42's crafting
/// tables.
pub fn is_neutral_item(item: ItemId) -> bool {
    NEUTRAL_CRAFTING.tiers.iter().any(|tier| {
        tier.artifact_pools
            .iter()
            .any(|pool| pool.artifacts.iter().any(|a| a.item == item))
            || tier.enchantments.global.iter().any(|e| e.item == item)
            || tier.enchantments.strength.iter().any(|e| e.item == item)
            || tier.enchantments.agility.iter().any(|e| e.item == item)
            || tier
                .enchantments
                .intelligence
                .iter()
                .any(|e| e.item == item)
            || tier.enchantments.universal.iter().any(|e| e.item == item)
    })
}

/// The 1-based tier (`1..=NEUTRAL_CRAFTING.tiers.len()`) in which neutral artifact `item` first
/// appears, or `None` if `item` is not a neutral artifact.
pub fn neutral_artifact_tier(item: ItemId) -> Option<u8> {
    NEUTRAL_CRAFTING
        .tiers
        .iter()
        .enumerate()
        .find_map(|(idx, tier)| {
            tier.artifact_pools
                .iter()
                .any(|pool| pool.artifacts.iter().any(|a| a.item == item))
                .then_some((idx + 1) as u8)
        })
}

/// The enchantment level offered for `item` at 1-based `tier`, or `None` if `tier` is out of
/// range or `item` is not a neutral enchantment offered at that tier.
pub fn neutral_enchantment_level(tier: u8, item: ItemId) -> Option<u8> {
    let row = NEUTRAL_CRAFTING
        .tiers
        .get(usize::from(tier.checked_sub(1)?))?;
    let e = &row.enchantments;
    e.global
        .iter()
        .chain(e.strength)
        .chain(e.agility)
        .chain(e.intelligence)
        .chain(e.universal)
        .find(|entry| entry.item == item)
        .map(|entry| entry.level)
}

/// The canonical default enchantment at 1-based `tier` (a passive-stat global enchantment that
/// avoids distorting debuff durations or spell amplification in neutral staging tests).
pub fn default_neutral_enchantment(tier: u8) -> Option<NeutralEnchantment> {
    let globals = NEUTRAL_CRAFTING
        .tiers
        .get(usize::from(tier.checked_sub(1)?))?
        .enchantments
        .global;
    // Tier 4's global[0] is Timeless (+15% debuff duration / spell amp); prefer Fleetfooted
    // (ItemId(224), movement speed) when present so enchantment=None does not skew debuff timers.
    globals
        .iter()
        .find(|e| e.item == ItemId(224))
        .or_else(|| globals.first())
        .copied()
}

/// Whether [`draw_neutral_offer`] tops up remaining artifact slots to `tier.artifact_options` from
/// unpicked pool entries when no keep-current artifact fills the final slot (Tier 1 sets
/// `trinket_options = 5` across 4 pools × 1 draw). Off: Valve's 7.42 Artifact Pools rule gives one
/// choice per pool, and a top-up would offer a second artifact of an already drawn pool.
pub const TOP_UP_ARTIFACT_OPTIONS: bool = false;

/// Draws a deterministic neutral crafting offer for 1-based `tier` and hero `primary` attribute.
///
/// Draws `pool.draws` artifacts without replacement by weight from each of the tier's
/// `artifact_pools`, appends `current_artifact` (if held and not already offered) as the
/// keep-current option up to `tier.artifact_options`, and when [`TOP_UP_ARTIFACT_OPTIONS`] is set
/// tops up any remaining artifact slots up to `tier.artifact_options` from unpicked weighted
/// artifacts across the tier's pools. Draws up to `tier.enchantment_options` enchantments
/// uniformly without replacement from the tier's global + primary-attribute pools.
pub fn draw_neutral_offer(
    tier: u8,
    primary: Option<Attribute>,
    current_artifact: Option<ItemId>,
    mut below: impl FnMut(u32) -> u32,
) -> Option<NeutralOffer> {
    if tier == 0 || tier as usize > NEUTRAL_CRAFTING.tiers.len() {
        return None;
    }
    let def = &NEUTRAL_CRAFTING.tiers[(tier - 1) as usize];
    let mut offer = NeutralOffer {
        tier,
        ..NeutralOffer::EMPTY
    };
    let max_artifacts = usize::from(def.artifact_options).min(MAX_NEUTRAL_ARTIFACTS);
    for pool in def.artifact_pools {
        draw_from_pool(pool, max_artifacts, &mut offer, &mut below);
    }
    if let Some(current) = current_artifact
        && usize::from(offer.artifact_count) < max_artifacts
        && !offer.artifacts().contains(&current)
    {
        offer.artifacts[usize::from(offer.artifact_count)] = current;
        offer.artifact_count += 1;
    }
    if TOP_UP_ARTIFACT_OPTIONS {
        fill_remaining_artifacts(def.artifact_pools, max_artifacts, &mut offer, &mut below);
    }
    draw_enchantments(def, primary, &mut offer, &mut below);
    Some(offer)
}

fn fill_remaining_artifacts(
    pools: &[NeutralArtifactPool],
    max_artifacts: usize,
    offer: &mut NeutralOffer,
    below: &mut impl FnMut(u32) -> u32,
) {
    while usize::from(offer.artifact_count) < max_artifacts {
        let mut total_weight = 0u32;
        for pool in pools {
            for artifact in pool.artifacts {
                if !offer.artifacts().contains(&artifact.item) {
                    total_weight = total_weight.saturating_add(artifact.weight);
                }
            }
        }
        if total_weight == 0 {
            break;
        }
        let mut roll = below(total_weight);
        let mut chosen = None;
        'find: for pool in pools {
            for artifact in pool.artifacts {
                if artifact.weight == 0 || offer.artifacts().contains(&artifact.item) {
                    continue;
                }
                if roll < artifact.weight {
                    chosen = Some(artifact.item);
                    break 'find;
                }
                roll -= artifact.weight;
            }
        }
        let Some(id) = chosen else {
            break;
        };
        offer.artifacts[usize::from(offer.artifact_count)] = id;
        offer.artifact_count += 1;
    }
}

fn draw_from_pool(
    pool: &NeutralArtifactPool,
    max_artifacts: usize,
    offer: &mut NeutralOffer,
    below: &mut impl FnMut(u32) -> u32,
) {
    let mut picked = [false; 16];
    assert!(pool.artifacts.len() <= picked.len());
    let draws = usize::from(pool.draws).min(pool.artifacts.len());
    for _ in 0..draws {
        if usize::from(offer.artifact_count) >= max_artifacts {
            break;
        }
        let mut total_weight = 0u32;
        for (idx, artifact) in pool.artifacts.iter().enumerate() {
            if !picked[idx] {
                total_weight = total_weight.saturating_add(artifact.weight);
            }
        }
        if total_weight == 0 {
            break;
        }
        let mut roll = below(total_weight);
        let mut chosen = None;
        for (idx, artifact) in pool.artifacts.iter().enumerate() {
            if picked[idx] || artifact.weight == 0 {
                continue;
            }
            if roll < artifact.weight {
                chosen = Some(idx);
                break;
            }
            roll -= artifact.weight;
        }
        let Some(idx) = chosen else {
            break;
        };
        picked[idx] = true;
        offer.artifacts[usize::from(offer.artifact_count)] = pool.artifacts[idx].item;
        offer.artifact_count += 1;
    }
}

fn draw_enchantments(
    def: &NeutralTier,
    primary: Option<Attribute>,
    offer: &mut NeutralOffer,
    below: &mut impl FnMut(u32) -> u32,
) {
    let specific = match primary {
        Some(Attribute::Strength) => def.enchantments.strength,
        Some(Attribute::Agility) => def.enchantments.agility,
        Some(Attribute::Intelligence) => def.enchantments.intelligence,
        None => def.enchantments.universal,
    };
    let mut candidates = [NeutralEnchantmentView {
        item: ItemId(0),
        level: 0,
    }; 16];
    let mut count = 0usize;
    for entry in def.enchantments.global.iter().chain(specific.iter()) {
        if candidates[..count]
            .iter()
            .any(|seen| seen.item == entry.item)
        {
            continue;
        }
        assert!(count < candidates.len());
        candidates[count] = NeutralEnchantmentView {
            item: entry.item,
            level: entry.level,
        };
        count += 1;
    }
    let want = usize::from(def.enchantment_options)
        .min(MAX_NEUTRAL_ENCHANTMENTS)
        .min(count);
    for slot in 0..want {
        let remaining = count - slot;
        let pick = slot + (below(remaining as u32) as usize);
        candidates.swap(slot, pick);
        offer.enchantments[slot] = candidates[slot];
    }
    offer.enchantment_count = want as u8;
}

/// Pure admission check shared by server and client for [`Order::CraftNeutral`].
#[allow(clippy::too_many_arguments)]
pub const fn craft_neutral_refusal(
    enabled: bool,
    game_seconds: Option<u32>,
    madstone: u16,
    crafted_tier: u8,
    recrafts: u16,
    artifact_count: usize,
    enchantment_count: usize,
    artifact: u8,
    enchantment: u8,
) -> Result<(), RejectReason> {
    if !enabled {
        return Err(RejectReason::NeutralItemsDisabled);
    }
    let Some(tier) = next_neutral_tier(crafted_tier) else {
        return Err(RejectReason::NeutralTierLocked);
    };
    if !neutral_tier_unlocked(tier, game_seconds) {
        return Err(RejectReason::NeutralTierLocked);
    }
    let Some(cost) = neutral_craft_cost(crafted_tier, recrafts) else {
        return Err(RejectReason::NeutralTierLocked);
    };
    if madstone < cost {
        return Err(RejectReason::NotEnoughMadstone);
    }
    if (artifact as usize) >= artifact_count || (enchantment as usize) >= enchantment_count {
        return Err(RejectReason::InvalidNeutralChoice);
    }
    Ok(())
}

/// Whether a seat in this state may craft some choice of its next offer now: the tier is
/// unlocked and the Madstone covers the cost.
///
/// A side is told what its offer holds only then, so it learns no option of a tier before it can
/// take one (the hidden-information rule of [`NeutralCraftingView`]).
///
/// [`NeutralCraftingView`]: dotaoss_proto::NeutralCraftingView
pub const fn neutral_offer_open(
    game_seconds: Option<u32>,
    madstone: u16,
    crafted_tier: u8,
    recrafts: u16,
) -> bool {
    craft_neutral_refusal(
        true,
        game_seconds,
        madstone,
        crafted_tier,
        recrafts,
        1,
        1,
        0,
        0,
    )
    .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::item_by_key;

    #[test]
    fn every_neutral_crafting_key_resolves_to_a_registered_unbuyable_item() {
        for tier in NEUTRAL_CRAFTING.tiers {
            for pool in tier.artifact_pools {
                for artifact in pool.artifacts {
                    let def = crate::item_def(artifact.item)
                        .unwrap_or_else(|| panic!("unregistered artifact {:?}", artifact.item));
                    assert!(def.unbuyable, "{} must not be buyable", def.key);
                    assert!(
                        !def.limits.sellable || artifact.item == ItemId::REVENANTS_BROOCH,
                        "{} must not be sellable",
                        def.key
                    );
                }
            }
            for ench in tier
                .enchantments
                .global
                .iter()
                .chain(tier.enchantments.strength)
                .chain(tier.enchantments.agility)
                .chain(tier.enchantments.intelligence)
                .chain(tier.enchantments.universal)
            {
                let def = crate::item_def(ench.item)
                    .unwrap_or_else(|| panic!("unregistered enchantment {:?}", ench.item));
                assert!(def.unbuyable, "{} must not be buyable", def.key);
                assert!(!def.limits.sellable, "{} must not be sellable", def.key);
            }
        }
    }

    #[test]
    fn tier_timing_costs_and_caps_match_742_data() {
        assert_eq!(unlocked_neutral_tiers(None), 0);
        assert_eq!(unlocked_neutral_tiers(Some(0)), 1);
        assert_eq!(unlocked_neutral_tiers(Some(899)), 1);
        assert_eq!(unlocked_neutral_tiers(Some(900)), 2);
        assert_eq!(unlocked_neutral_tiers(Some(1200)), 2);
        assert_eq!(unlocked_neutral_tiers(Some(1800)), 3);
        assert_eq!(unlocked_neutral_tiers(Some(3000)), 4);

        assert_eq!(neutral_craft_cost(0, 0), Some(6));
        assert_eq!(neutral_craft_cost(1, 0), Some(10));
        assert_eq!(neutral_craft_cost(2, 0), Some(10));
        assert_eq!(neutral_craft_cost(3, 0), Some(14));
        assert_eq!(neutral_craft_cost(4, 0), Some(20));
        assert_eq!(neutral_craft_cost(4, 1), Some(26));

        assert_eq!(madstone_cap(0, None), Some(0));
        assert_eq!(madstone_cap(0, Some(0)), Some(6));
        assert_eq!(madstone_cap(1, Some(300)), Some(0));
        assert_eq!(madstone_cap(0, Some(900)), Some(16));
        assert_eq!(madstone_cap(1, Some(900)), Some(10));
        assert_eq!(madstone_cap(4, Some(3899)), Some(0));
        assert_eq!(madstone_cap(4, Some(3900)), None);

        assert_eq!(
            camp_madstone_award(CampKind::Small),
            MadstoneAward::of(2, 1)
        );
        assert_eq!(
            camp_madstone_award(CampKind::Medium),
            MadstoneAward::of(2, 1)
        );
        assert_eq!(
            camp_madstone_award(CampKind::Large),
            MadstoneAward::of(3, 2)
        );
        assert_eq!(
            camp_madstone_award(CampKind::Ancient),
            MadstoneAward::of(4, 3)
        );
    }

    #[test]
    fn universal_damage_rounding_and_base_hero_constants_match_742() {
        use dotaoss_proto::{Attributes, Fixed};
        // Live Dota 7.42 Death Prophet L1 (total attributes 61.0 -> 27), L10 (143.8 -> 64),
        // and L20 (310.8 -> 139) snapshots from `replay-crosscheck-core-742.md`.
        let dp_l10 = Attributes {
            strength: Fixed::from_ratio(488, 10),
            agility: Fixed::from_ratio(420, 10),
            intelligence: Fixed::from_ratio(530, 10),
        };
        assert_eq!(crate::primary_damage(dp_l10, None), 64);
        let dp_l20 = Attributes {
            strength: Fixed::from_ratio(1038, 10),
            agility: Fixed::from_ratio(920, 10),
            intelligence: Fixed::from_ratio(1150, 10),
        };
        assert_eq!(crate::primary_damage(dp_l20, None), 139);
        assert_eq!(crate::rules::HERO_HP, 200);
        assert_eq!(crate::rules::HERO_MANA, 75);
        assert_eq!(crate::rules::HERO_ATTACK_TIME, 1700);
    }

    #[test]
    fn draw_offer_is_deterministic_respects_primary_attribute_and_keeps_current_on_tier2() {
        let mut seed = 17u32;
        let mut roll = |n: u32| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed % n
        };
        // Tier 1 has `trinket_options = 5` across 4 pools × 1 draw and no prior artifact to keep:
        // one choice per pool (Valve's 7.42 Artifact Pools rule) leaves 4.
        let t1_str = draw_neutral_offer(1, Some(Attribute::Strength), None, &mut roll).expect("t1");
        let expected_t1 = if TOP_UP_ARTIFACT_OPTIONS {
            usize::from(NEUTRAL_CRAFTING.tiers[0].artifact_options)
        } else {
            NEUTRAL_CRAFTING.tiers[0]
                .artifact_pools
                .iter()
                .map(|pool| usize::from(pool.draws))
                .sum()
        };
        assert_eq!(t1_str.artifacts().len(), expected_t1);
        assert_eq!(t1_str.artifacts().len(), 4);
        for (i, id) in t1_str.artifacts().iter().enumerate() {
            assert!(
                !t1_str.artifacts()[i + 1..].contains(id),
                "offered artifacts must be distinct"
            );
        }
        assert_eq!(t1_str.enchantments().len(), 4);

        let kept = t1_str.artifacts()[0];
        let t2_str =
            draw_neutral_offer(2, Some(Attribute::Strength), Some(kept), &mut roll).expect("t2");
        assert_eq!(
            t2_str.artifacts().len(),
            usize::from(NEUTRAL_CRAFTING.tiers[1].artifact_options)
        );
        assert!(t2_str.artifacts().contains(&kept));
        assert_eq!(t2_str.enchantments().len(), 5);
    }

    #[test]
    fn universal_primary_none_draws_from_universal_enchantment_pool() {
        let mut seed = 23u32;
        let mut roll = |n: u32| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed % n
        };
        let t2_uni = draw_neutral_offer(2, None, None, &mut roll).expect("t2 universal");
        let titanic = item_by_key("item_enhancement_titanic").expect("titanic");
        let crude = item_by_key("item_enhancement_crude").expect("crude");
        assert!(
            t2_uni.enchantments().iter().any(|e| e.item == titanic),
            "Universal (primary: None) Tier 2 offer must include Titanic from the universal pool"
        );
        assert!(
            !t2_uni.enchantments().iter().any(|e| e.item == crude),
            "Universal Tier 2 offer must not fall back to Strength-only Crude"
        );

        let t4_uni = draw_neutral_offer(4, None, None, &mut roll).expect("t4 universal");
        let manic = item_by_key("item_enhancement_manic").expect("manic");
        let hulking = item_by_key("item_enhancement_hulking").expect("hulking");
        assert!(
            t4_uni.enchantments().iter().any(|e| e.item == manic),
            "Universal Tier 4 offer must include Manic from the universal pool"
        );
        assert!(
            !t4_uni.enchantments().iter().any(|e| e.item == hulking),
            "Universal Tier 4 offer must not fall back to Strength-only Hulking"
        );
    }

    /// Valve's 7.42 Artifact Pools rule: one choice from each pool, besides the kept artifact.
    #[test]
    fn every_offer_draws_one_artifact_from_each_pool_besides_the_kept_one() {
        let tiers = NEUTRAL_CRAFTING.tiers;
        for tier in 1..=tiers.len() as u8 {
            let pools = tiers[usize::from(tier - 1)].artifact_pools;
            let own = pools[0].artifacts[0].item;
            let foreign =
                tiers[usize::from(tier) % tiers.len()].artifact_pools[0].artifacts[0].item;
            for current in [None, Some(foreign), Some(own)] {
                for start in 0..64u32 {
                    let mut seed = start;
                    let roll = |n: u32| {
                        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                        (seed >> 8) % n
                    };
                    let offer = draw_neutral_offer(tier, None, current, roll).expect("offer");
                    for pool in pools {
                        let holds = |id: ItemId| pool.artifacts.iter().any(|a| a.item == id);
                        let drawn = offer
                            .artifacts()
                            .iter()
                            .filter(|&&id| Some(id) != current && holds(id))
                            .count();
                        if current.is_some_and(holds) {
                            assert!(drawn <= usize::from(pool.draws), "tier {tier}: {offer:?}");
                        } else {
                            assert_eq!(drawn, usize::from(pool.draws), "tier {tier}: {offer:?}");
                        }
                    }
                    let extra = offer.artifacts().len().checked_sub(pools.len());
                    let kept = match current {
                        None => Some(0),
                        Some(id) if id == foreign => Some(1),
                        Some(_) => extra.filter(|&kept| kept <= 1),
                    };
                    assert_eq!(extra, kept, "tier {tier}: {offer:?}");
                }
            }
        }
    }
}

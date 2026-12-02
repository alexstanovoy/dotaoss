//! How the sources of a carried stat that does not all stack combine: by lineage, by the stacking
//! groups Dota's notes name, and across sources by each stat's own rule.

use bota_proto::ItemId;

use crate::item::{STACKING_STATS, Source, StackingStat};
use crate::{Carried, CarriedItem, carried_bonus};

/// The stacking rule of the stat `get` reads.
fn rule_of(get: fn(&Carried) -> i32) -> &'static StackingStat {
    let probe = Carried {
        cast_range_bonus: 1,
        cooldown_cut_bp: 2,
        ..Carried::default()
    };
    STACKING_STATS
        .iter()
        .find(|stat| (stat.get)(&probe) == get(&probe))
        .expect("a stacking stat")
}

fn carried(items: &[ItemId]) -> Carried {
    carried_bonus(
        items.iter().map(|&id| CarriedItem {
            id,
            level: 1,
            passive: true,
            charges: 0,
            mode: None,
        }),
        false,
    )
}

/// Aether Lens and Dagon share one cast range bonus (Dota 7.41, Dagon: "Cast Range Bonus does
/// not stack with Aether Lens or multiple Dagons"): the lens is in that group, so two lenses carry
/// one bonus, while a source outside every group (a neutral enhancement's, Dota's Keen-eyed +125)
/// adds to it.
#[test]
fn the_aether_lens_shares_a_cast_range_group_and_other_sources_add() {
    let rule = rule_of(|carried| carried.cast_range_bonus);
    assert_eq!(rule.source(ItemId::AETHER_LENS, false), Source::Group(0));
    // 7.42: "Cast Range bonus decreased from +225 to +200".
    let lens = carried(&[ItemId::AETHER_LENS]).cast_range_bonus;
    assert_eq!(lens, 200);
    assert_eq!(
        carried(&[ItemId::AETHER_LENS, ItemId::AETHER_LENS]).cast_range_bonus,
        200
    );
    assert_eq!((rule.stack)(lens, 125), 325, "another source adds");
}

/// Cooldown reductions of different sources multiply (Dota 7.31: "Cooldown Reduction stacking is
/// now multiplicative"): Octarine Core's 20% (7.42: "decreased from +25% to +20%") and Dota's
/// Feverish 15% leave 0.80 × 0.85 = 68% of a cooldown, a cut of 32%; two Octarine Cores cut 20%
/// once.
#[test]
fn cooldown_cuts_of_different_sources_multiply_and_one_lineage_counts_once() {
    let rule = rule_of(|carried| carried.cooldown_cut_bp);
    let core = carried(&[ItemId::OCTARINE_CORE]).cooldown_cut_bp;
    assert_eq!(core, 2_000);
    assert_eq!(
        carried(&[ItemId::OCTARINE_CORE, ItemId::OCTARINE_CORE]).cooldown_cut_bp,
        2_000
    );
    assert_eq!((rule.stack)(core, 1_500), 3_200);
}

/// 7.42 (`C48` / `COMB-08`): multiple copies of `item_voodoo_mask` stack spell lifesteal
/// additively, while multiple copies of `item_bloodstone` or `item_veil_of_discord` still
/// deduplicate under `By::Item`.
#[test]
fn voodoo_mask_stacks_additively_while_bloodstone_and_veil_deduplicate() {
    let bloodstone = crate::item_by_key("item_bloodstone").expect("bloodstone");
    let veil = crate::item_by_key("item_veil_of_discord").expect("veil");
    let one_voodoo = carried(&[ItemId::VOODOO_MASK]).spell_lifesteal_pct;
    assert_eq!(one_voodoo, 15);
    assert_eq!(
        carried(&[ItemId::VOODOO_MASK, ItemId::VOODOO_MASK]).spell_lifesteal_pct,
        30
    );
    let one_bloodstone = carried(&[bloodstone]).spell_lifesteal_pct;
    assert!(one_bloodstone > 0);
    assert_eq!(
        carried(&[bloodstone, bloodstone]).spell_lifesteal_pct,
        one_bloodstone
    );
    let one_veil = carried(&[veil]).spell_lifesteal_pct;
    assert!(one_veil > 0);
    assert_eq!(carried(&[veil, veil]).spell_lifesteal_pct, one_veil);
    assert_eq!(
        carried(&[
            ItemId::VOODOO_MASK,
            ItemId::VOODOO_MASK,
            bloodstone,
            bloodstone
        ])
        .spell_lifesteal_pct,
        30 + one_bloodstone
    );
}

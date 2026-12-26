//! How the sources of a carried stat that does not all stack combine: by lineage, by the stacking
//! groups Dota's notes name, and across sources by each stat's own rule.

use dotaoss_proto::ItemId;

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

/// Global cooldown rates multiply across distinct sources (`cut_rate` / `cooldown_after`):
/// Octarine Core (20%) = 0.80, Feverish (15%) = 0.85, Arcane Rune (25%) = 0.75, Nyx Burrow
/// (25%) = 0.75 -> Octarine+Arcane = 0.60, Octarine+Feverish = 0.68,
/// Octarine+Feverish+Arcane = 0.51.
#[test]
fn cooldown_rate_cut_and_cooldown_after_multiply_across_distinct_sources() {
    use crate::rules::NOMINAL_BP;
    use crate::{cooldown_after, cut_rate};

    let oct = cut_rate(NOMINAL_BP, 2_000);
    let fev = cut_rate(NOMINAL_BP, 1_500);
    let arc = cut_rate(NOMINAL_BP, 2_500);
    assert_eq!((oct, fev, arc), (8_000, 8_500, 7_500));

    let oct_arc = cut_rate(oct, 2_500);
    let oct_fev = cut_rate(oct, 1_500);
    let all_three = cut_rate(oct_fev, 2_500);
    assert_eq!((oct_arc, oct_fev, all_three), (6_000, 6_800, 5_100));

    // Base 30 s (900 ticks): 24.0 s (720t), 18.0 s (540t), 20.4 s (612t), 15.3 s (459t).
    assert_eq!(cooldown_after(900, oct), 720);
    assert_eq!(cooldown_after(900, oct_arc), 540);
    assert_eq!(cooldown_after(900, oct_fev), 612);
    assert_eq!(cooldown_after(900, all_three), 459);
    assert_eq!(cooldown_after(0, all_three), 0);
}

/// 7.42a (`S09-23`): duplicate spell lifesteal items (`item_voodoo_mask`, `item_bloodstone`,
/// `item_veil_of_discord`) stack additively per carried copy (`By::Each`).
#[test]
fn spell_lifesteal_items_stack_additively_across_duplicates() {
    let bloodstone = crate::item_by_key("item_bloodstone").expect("bloodstone");
    let veil = crate::item_by_key("item_veil_of_discord").expect("veil");
    let one_voodoo = carried(&[ItemId::VOODOO_MASK]).spell_lifesteal_pct;
    assert_eq!(one_voodoo, 15);
    assert_eq!(
        carried(&[ItemId::VOODOO_MASK, ItemId::VOODOO_MASK]).spell_lifesteal_pct,
        30
    );
    let one_bloodstone = carried(&[bloodstone]).spell_lifesteal_pct;
    assert_eq!(one_bloodstone, 20);
    assert_eq!(carried(&[bloodstone, bloodstone]).spell_lifesteal_pct, 40);
    let one_veil = carried(&[veil]).spell_lifesteal_pct;
    assert_eq!(one_veil, 18);
    assert_eq!(carried(&[veil, veil]).spell_lifesteal_pct, 36);
    assert_eq!(
        carried(&[
            ItemId::VOODOO_MASK,
            ItemId::VOODOO_MASK,
            bloodstone,
            bloodstone
        ])
        .spell_lifesteal_pct,
        70
    );
}

/// The world hands auras out by how many others each gives way to, so that what one gives way to is
/// out before it.
#[test]
fn an_aura_gives_way_to_more_auras_than_any_of_those_does() {
    let auras: Vec<_> = crate::ITEMS
        .iter()
        .flat_map(|def| {
            let effect = |aura: &crate::ItemAura| def.modifiers[usize::from(aura.index)].effect;
            def.auras
                .iter()
                .map(move |aura| (effect(aura), aura.yields_to))
        })
        .collect();
    for (effect, yields_to) in &auras {
        for (stronger, others) in auras.iter().filter(|(aura, _)| yields_to.contains(aura)) {
            assert!(others.len() < yields_to.len(), "{effect:?} to {stronger:?}");
        }
    }
}

//! What an item is to a match is all of its row: two builds that differ on any number or rule of
//! an item must not meet on it.

use dotaoss_proto::{Aim, ItemId};

use crate::catalogue::item_digest;
use crate::{AllyUse, Behavior, ItemDef, Spends, UseSpec, item_def};

/// A field of a row, by its name, and a change of it.
type Change = (&'static str, fn(&mut ItemDef));

#[test]
fn every_rule_of_an_item_moves_its_digest() {
    static LEVEL_SAMPLE: [crate::Carried; 1] = [crate::Carried {
        hp: 10,
        ..crate::NOTHING
    }];
    let bottle = *item_def(ItemId::BOTTLE).expect("the Bottle is in the catalogue");
    let changes: [Change; 49] = [
        ("wait key", |d| d.wait_key = Some(ItemId::REFRESHER_SHARD)),
        ("inventory cooldown", |d| d.cooldown_in_inventory = true),
        ("public loot", |d| d.public_loot = true),
        ("public placement", |d| d.public_placement = true),
        ("drop rule", |d| d.limits.droppable = false),
        ("sale rule", |d| d.limits.sellable = false),
        ("ground destruction", |d| d.limits.killable = false),
        ("backpack rule", |d| d.limits.backpack = false),
        ("initial sellback", |d| {
            d.limits.initially_sellable = !d.limits.initially_sellable
        }),
        ("use from the backpack", |d| {
            d.limits.used_from_backpack = !d.limits.used_from_backpack
        }),
        ("tempest clonability", |d| {
            d.tempest_clonable = !d.tempest_clonable
        }),
        ("pickup eligibility", |d| {
            d.pickup = crate::PickupEligibility::RealHero
        }),
        ("pickup lifetime", |d| d.pickup_lifetime = 1),
        ("reincarnation", |d| d.reincarnation = Some(1)),
        ("expiry recovery", |d| {
            d.expiry_recovery = Some(crate::Recovery {
                ticks: 1,
                health_pct: 20,
                mana_pct: 20,
            })
        }),
        ("retired", |d| d.retired = !d.retired),
        ("cast_range", |d| d.cast_range += 1),
        ("spends", |d| {
            d.spends = if d.spends == Spends::All {
                Spends::One
            } else {
                Spends::All
            };
        }),
        ("point", |d| d.point += 1),
        ("backswing", |d| d.backswing += 1),
        ("duration", |d| d.duration += 1),
        ("mana_deficit", |d| d.mana_deficit = !d.mana_deficit),
        ("immediate", |d| d.immediate = !d.immediate),
        ("ignores_channel", |d| {
            d.ignores_channel = !d.ignores_channel
        }),
        ("unbuyable", |d| d.unbuyable = !d.unbuyable),
        ("kept_empty", |d| d.kept_empty = !d.kept_empty),
        ("lifetime", |d| d.lifetime += 1),
        ("aim", |d| d.aim = Some(Aim::Point)),
        ("behavior", |d| d.behavior = d.behavior.and(Behavior::AOE)),
        ("values", |d| d.values = &[]),
        ("pierce potency", |d| d.pierce_uses_potency = true),
        ("ally_target", |d| d.ally_target = !d.ally_target),
        ("ally", |d| d.ally = Some(AllyUse::Effect { percent: 50 })),
        ("effect kind", |d| d.effect = UseSpec::None),
        ("effect health", |d| drink(d).health += 1),
        ("effect mana", |d| drink(d).mana += 1),
        ("effect ticks", |d| drink(d).ticks += 1),
        ("effect range", |d| drink(d).range += 1),
        ("flat_move_speed", |d| d.carried.flat_move_speed += 1),
        ("night_vision", |d| d.carried.night_vision += 1),
        ("base_damage_pct", |d| d.carried.base_damage_pct += 1),
        ("hp_pct", |d| d.carried.hp_pct += 1),
        ("attack_heal", |d| d.carried.attack_heal += 1),
        ("attack_return_hero", |d| d.carried.attack_return_hero += 1),
        ("attack_return_creep", |d| {
            d.carried.attack_return_creep += 1
        }),
        ("roll_count", |d| d.carried.roll_count += 1),
        ("max_damage", |d| d.carried.max_damage += 1),
        ("carried_levels", |d| d.carried_levels = &LEVEL_SAMPLE),
        ("channel_ms", |d| d.channel_ms = 750),
    ];
    assert_eq!(bottle.aim, Some(Aim::Own));
    assert!(!bottle.behavior.has(Behavior::AOE));
    assert!(!bottle.values.is_empty());
    assert_eq!(bottle.ally, None);
    for (field, change) in changes {
        let mut changed = bottle;
        change(&mut changed);
        assert_ne!(item_digest(&changed), item_digest(&bottle), "{field}");
    }
}

/// The Bottle's drink, which the effect cases change.
fn drink(def: &mut ItemDef) -> &mut crate::Drink {
    match &mut def.effect {
        UseSpec::Bottle(drink) => drink,
        _ => panic!("the Bottle drinks"),
    }
}

#[test]
fn the_current_prefix_before_roshan_items_has_a_pinned_digest() {
    let prefix = dotaoss_proto::CataloguePrefix {
        items: 88,
        // Independently measured on pristine landing main da726683, before Roshan, and moved since
        // by two rules of items of that prefix: the Magic Wand waits under the Magic Stick's
        // cooldown (`AbilitySharedCooldown` "magicwand", digested as its `wait_key`), and the
        // orbs' attack passives open their part of the digest with a tag of their own; and by
        // Dota 7.42's numbers of items in it (the Wraith Band's attack speed, the Null
        // Talisman's mana, the Phase Boots' speeds and damage, the Blood Grenade's restock, ...).
        // Poison Attack's hero-only target rule also belongs to this prefix, as does
        // Dota 7.42's 0.50s ward placement cooldown (Observer, Sentry, Dispenser)
        // and removing Blink Dagger's pre-7.42 960 overshoot clamp. Build 6997's
        // `IsTempestDoubleClonable` marks on the consumables, wards and Bottle of this prefix move
        // it too, as do the 1.00s standalone ward placement cooldowns (Observer, Sentry) and
        // item stacking/freshness rules, native targeting flags, starred recipe requirements,
        // and Buckler's PlayerCombatants aura reach.
        digest: 0xa25e_69a1_a9d2_b66f,
    };
    assert_eq!(
        crate::Catalogue::first(prefix.items)
            .expect("prefix")
            .prefix(),
        prefix
    );
    let shared = crate::Catalogue::agreeing(prefix).expect("the prefix agrees to its digest");
    assert_eq!(shared.prefix(), prefix);
}

#[test]
fn ward_digest_distinguishes_reordered_or_repeated_banner_level_payloads() {
    let banner = *item_def(ItemId::ROSHANS_BANNER).expect("banner");
    static REPEATED: [crate::WardDef; 3] = [crate::BANNER_WARDS[2]; 3];
    static REORDERED: [crate::WardDef; 3] = [
        crate::BANNER_WARDS[2],
        crate::BANNER_WARDS[1],
        crate::BANNER_WARDS[0],
    ];
    for units in [&REPEATED[..], &REORDERED[..]] {
        let mut changed = banner;
        let UseSpec::Ward { ticks, .. } = banner.effect else {
            panic!("ward");
        };
        changed.effect = UseSpec::Ward { units, ticks };
        assert_ne!(item_digest(&changed), item_digest(&banner));
    }
    let observer = *item_def(ItemId::OBSERVER_WARD).expect("observer");
    let mut changed = observer;
    let UseSpec::Ward { ticks, .. } = observer.effect else {
        panic!("ward");
    };
    changed.effect = UseSpec::Ward {
        units: &crate::SENTRY_WARDS,
        ticks,
    };
    assert_ne!(
        item_digest(&changed),
        item_digest(&observer),
        "same-kind singleton selection still has identity"
    );
}

#[test]
fn a_ward_dependency_must_fit_inside_its_containing_catalogue_prefix() {
    let mut observer = *item_def(ItemId::OBSERVER_WARD).expect("observer");
    let UseSpec::Ward { ticks, .. } = observer.effect else {
        panic!("ward");
    };
    observer.effect = UseSpec::Ward {
        units: &crate::BANNER_WARDS,
        ticks,
    };
    assert!(!crate::item_table::ward_sources_precede_item(&observer));
    let mut sentry = *item_def(ItemId::SENTRY_WARD).expect("sentry");
    sentry.effect = UseSpec::Ward {
        units: &crate::OBSERVER_WARDS,
        ticks,
    };
    assert!(crate::item_table::ward_sources_precede_item(&sentry));
}

/// Every optional part of an item's digest opens with a tag of its own, so that two different
/// rows can never feed the digest the same words: no two parts share a tag (the Orb of Blight's
/// attack passive and a pick-up range once both opened with 0xA2).
#[test]
fn every_digest_tag_opens_one_part_alone() {
    let source = include_str!("../catalogue.rs");
    let mut tags: Vec<&str> = source
        .match_indices("0x")
        .filter_map(|(at, _)| {
            let rest = &source[at + 2..];
            let end = rest
                .find(|c: char| !c.is_ascii_hexdigit() && c != '_')
                .unwrap_or(rest.len());
            // Optional digest tags are 2-3 hex digits; skip 64-bit FNV/pin constants.
            (2..=4).contains(&end).then_some(&source[at..at + 2 + end])
        })
        .collect();
    assert!(tags.len() > 10, "the tags are found: {tags:?}");
    tags.sort_unstable();
    let shared: Vec<&&str> = tags
        .windows(2)
        .filter(|w| w[0] == w[1])
        .map(|w| &w[0])
        .collect();
    assert!(
        shared.is_empty(),
        "tags opening more than one part: {shared:?}"
    );
}

/// Build 6997's `IsTempestDoubleClonable` "0" rows that DotaOSS carries, then the permanent upgrades
/// and the reincarnation: no copy of any of them reaches a Tempest Double's bag.
const UNCOPIED_BY_THE_DOUBLE: [&str; 34] = [
    "item_aegis",
    "item_aghanims_shard_roshan",
    "item_blood_grenade",
    "item_bottle",
    "item_cheese",
    "item_clarity",
    "item_dust",
    "item_enchanted_mango",
    "item_faerie_fire",
    "item_famango",
    "item_flask",
    "item_foragers_health",
    "item_foragers_stats",
    "item_foragers_mana",
    "item_gem",
    "item_greater_famango",
    "item_great_famango",
    "item_horn_of_battle_greater",
    "item_madstone_bundle",
    "item_rapier",
    "item_refresher_shard",
    "item_roshans_banner",
    "item_royale_with_cheese",
    "item_smoke_of_deceit",
    "item_tango",
    "item_tango_single",
    "item_ultimate_scepter_roshan",
    "item_ward_dispenser",
    "item_ward_observer",
    "item_ward_sentry",
    "item_moon_shard",
    "item_ultimate_scepter_2",
    "item_aghanims_shard",
    "item_recipe_ultimate_scepter_2",
];

#[test]
fn a_tempest_double_copies_no_consumable_ward_or_permanent_upgrade() {
    for key in UNCOPIED_BY_THE_DOUBLE {
        let def = item_def(crate::item_by_key(key).expect(key)).expect(key);
        assert!(!def.copyable_by_double(), "{key}");
    }
    let script_refused = crate::ITEMS.iter().filter(|def| !def.tempest_clonable);
    assert_eq!(script_refused.count(), 30);
    let refused = crate::ITEMS.iter().filter(|def| !def.copyable_by_double());
    assert_eq!(refused.count(), UNCOPIED_BY_THE_DOUBLE.len());
}

#[test]
fn a_tempest_double_copies_combat_items_and_the_scroll() {
    for key in [
        "item_black_king_bar",
        "item_mjollnir",
        "item_hand_of_midas",
        "item_travel_boots",
        "item_travel_boots_2",
        "item_refresher",
        "item_tpscroll",
        "item_ultimate_scepter",
        "item_branches",
        "item_magic_wand",
    ] {
        let def = item_def(crate::item_by_key(key).expect(key)).expect(key);
        assert!(def.copyable_by_double(), "{key}");
    }
}

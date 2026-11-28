//! What bota does with each item: its row of the catalog, built from what Dota's script gives
//! it (`items.rs`, by the item's key) and what that script cannot say: how a use is aimed and
//! what it does, and which of its values stand for which of bota's stats. Every number comes
//! from the script by its Dota key; a number written here is bota's own, and says why.

use bota_proto::{Aim, Attribute, Attributes, DamageKind, EffectId, Fixed, ItemId};

use super::items::*;
use crate::{
    ActiveBlock, Affects, AllyUse, AreaEffectSpec, AreaSupport, AreaWaveSpec, BlinkLand,
    Bloodslinger, Buff, Carried, ChargeBarrier, Control, DamageBlock, DamagePulse, DeathCharge,
    Dec, Dispel, Drink, EchoStrike, EffectDamage, ForceKind, Grenade, HeroUpgrade, HolyLocket,
    Immunity, InvisSpec, ItemAura, ItemBarrier, ItemData, ItemDef, ItemModifier, ItemTargetTeam,
    LOTUS_TAKE_RANGE, MagicBlock, Mend, MovementSteal, NOTHING, Odds, OnAttack, PLAIN,
    PermanentItem, Pool, ProcTargets, ProximityCooldown, Reach, Recipe, RestorationAura, Scroll,
    SoulRelease, SpellCastProc, SpellShieldSpec, Spends, Stat, Stock, Strike, TargetEffectSpec,
    UpgradeOn, UseSpec, hundredths_per_second, points, points_with, rules,
};

const ASSAULT_ARMOR_AURA: EffectId = EffectId(113);
const VLADMIR_AURA: EffectId = EffectId(115);
const RISTULS_AURA: EffectId = EffectId(177);
const SPELL_WEAKNESS: EffectId = EffectId(176);

/// Neutral items sit in the dedicated neutral slot and cannot be dropped, sold, destroyed, or
/// moved to the backpack.
const NEUTRAL_LIMITS: crate::ItemLimits = crate::ItemLimits {
    droppable: false,
    sellable: false,
    initially_sellable: false,
    killable: false,
    backpack: false,
    used_from_backpack: false,
};

/// The row of an item as its script gives it; a row of the catalog adds what bota does with it.
const fn from(d: &ItemData) -> ItemDef {
    assert!(
        d.charges <= u8::MAX as u16,
        "item initial charges exceed u8"
    );
    from_with_charges(d, d.charges as u8)
}

const fn from_with_charges(d: &ItemData, charges: u8) -> ItemDef {
    ItemDef {
        id: d.id,
        key: d.key,
        retired: d.retired,
        cost: d.cost,
        secret_shop: d.secret_shop,
        charges,
        max_charges: d.max_charges,
        charge_restore_ticks: d.charge_restore_time.ticks(),
        stack_limit: d.stack,
        cooldown: d.cooldown.ticks(),
        mana_cost: d.mana,
        health_cost: d.health,
        stock: match d.stock {
            Some(stock) => Some(Stock {
                initial: stock.initial,
                max: stock.max,
                restock_ticks: stock.every.ticks(),
                opens_ticks: stock.opens.ticks(),
            }),
            None => None,
        },
        cast_range: d.cast_range,
        target_team: d.target_team,
        target_types: d.target_types,
        target_flags: d.target_flags,
        behavior: d.behavior,
        values: d.values,
        point: d.cast_point.0,
        duration: d.channel.ticks(),
        channel_ms: d.channel.0,
        unbuyable: !d.purchasable,
        wait_group: d.shared_cooldown,
        limits: d.limits,
        cooldown_in_inventory: d.cooldown_in_inventory,
        disassemble: d.disassemble,
        tempest_clonable: d.tempest_clonable,
        components: if d.builds.is_empty() {
            &[]
        } else {
            d.builds[0]
        },
        recipe_starred_parts: d.recipe_starred_parts,
        ..PLAIN
    }
}

/// Neutral artifact or enchantment row: non-droppable, non-sellable, non-backpackable, and
/// non-consumable (some enchantments like Greedy store a GPM cap in `ItemInitialCharges`).
const fn neutral_from(d: &ItemData) -> ItemDef {
    ItemDef {
        limits: NEUTRAL_LIMITS,
        ..from_with_charges(d, 0)
    }
}

const fn carried(d: &ItemData, carried: Carried) -> ItemDef {
    ItemDef { carried, ..from(d) }
}

const fn carried_neutral(d: &ItemData, carried: Carried) -> ItemDef {
    ItemDef {
        carried,
        ..neutral_from(d)
    }
}

/// A value's `level`-th (0-based) entry, clamping to the last entry for shorter lists.
const fn val_at(d: &ItemData, key: &str, level: usize) -> Dec {
    let levels = d.value(key);
    let last = levels.len() - 1;
    levels[if level < last { level } else { last }]
}

const fn int_at(d: &ItemData, key: &str, level: usize) -> i32 {
    val_at(d, key, level).int()
}

const fn regen_at(d: &ItemData, key: &str, level: usize) -> Fixed {
    hundredths_per_second(val_at(d, key, level).hundredths())
}

const fn neg_regen_at(d: &ItemData, key: &str, level: usize) -> Fixed {
    hundredths_per_second(-val_at(d, key, level).hundredths())
}

const fn armor_at(d: &ItemData, key: &str, level: usize) -> Fixed {
    Fixed::from_ratio(val_at(d, key, level).0, 1000)
}

const fn odds_at(d: &ItemData, key: &str, level: usize) -> Odds {
    let value = int_at(d, key, level);
    assert!(value >= 0 && value <= 100, "a chance past 100%");
    Odds::percent(value as u8)
}

const fn bp_at(d: &ItemData, key: &str, level: usize) -> i32 {
    let value = int_at(d, key, level);
    assert!(value >= 0 && value < 100, "a share past 100%");
    value * rules::NOMINAL_BP / 100
}

const fn bp_dec_at(d: &ItemData, key: &str, level: usize) -> i32 {
    // Percent with up to two decimal places (e.g. 1.5% -> 150 bp).
    val_at(d, key, level).hundredths()
}

/// A value's first level as a whole number.
const fn int(d: &ItemData, key: &str) -> i32 {
    d.first(key).int()
}

/// A value's first level as a count a byte holds.
const fn byte(d: &ItemData, key: &str) -> u8 {
    let value = int(d, key);
    assert!(
        value >= 0 && value <= u8::MAX as i32,
        "more than a byte holds"
    );
    value as u8
}

/// A value's first level as a chance, in percent.
const fn odds(d: &ItemData, key: &str) -> Odds {
    let value = int(d, key);
    assert!(
        value >= 0 && value <= 100,
        "a chance past a hundred percent"
    );
    Odds::percent(value as u8)
}

/// A value's first level as a span in ticks.
const fn ticks(d: &ItemData, key: &str) -> u32 {
    d.first(key).secs().ticks()
}

/// A value's first level, regeneration a second, as a tick's worth.
const fn regen(d: &ItemData, key: &str) -> Fixed {
    hundredths_per_second(d.first(key).hundredths())
}

/// A value's first level, a percent of magic resistance, in basis points.
const fn magic_resist(d: &ItemData, key: &str) -> i32 {
    let value = int(d, key);
    assert!(
        value >= 0 && value < 100,
        "a magic resistance past all of it"
    );
    value * rules::NOMINAL_BP / 100
}

/// A value's first level, armor written as a reduction (`-2`), as the armor it takes off.
const fn armor_taken(d: &ItemData, key: &str) -> Fixed {
    let value: Dec = d.first(key);
    assert!(value.0 < 0, "an armor reduction is written below zero");
    Fixed::from_ratio(-value.0, 1000)
}

/// Whether what the item does to enemies goes through spell immunity: its `SpellImmunityType`.
const fn pierces_immunity(d: &ItemData) -> bool {
    matches!(d.immunity, Immunity::Pierced)
}

/// A value's first level, a percent, in basis points of [`rules::NOMINAL_BP`].
const fn bp(d: &ItemData, key: &str) -> i32 {
    let value = int(d, key);
    assert!(value >= 0 && value < 100, "a share past all of it");
    value * rules::NOMINAL_BP / 100
}

/// A value's first level, a percent with up to two decimals, in basis points.
const fn hundredths_bp(d: &ItemData, key: &str) -> i32 {
    d.first(key).hundredths()
}

/// A value's first level as armor.
const fn armor(d: &ItemData, key: &str) -> Fixed {
    let value: Dec = d.first(key);
    Fixed::from_ratio(value.0, 1000)
}

/// A drink that mends `pool` by the value `per_second` for the value `duration`.
const fn mend(d: &ItemData, pool: Pool, per_second: &str, duration: &str, tree: bool) -> Mend {
    let per_second = d.first(per_second);
    let seconds = d.first(duration);
    Mend {
        pool,
        total: per_second.0 * seconds.0 / 1_000_000,
        ticks: seconds.secs().ticks(),
        eats_a_tree: tree,
        breaks: !tree,
    }
}

/// An item that adds one attribute's `bonus_*` value and nothing else.
const fn attribute(d: &ItemData, which: Attribute, key: &str) -> ItemDef {
    ItemDef {
        carried: Carried {
            attributes: points(which, int(d, key)),
            ..NOTHING
        },
        ..from(d)
    }
}

/// An item that adds its `bonus_damage` and nothing else.
const fn damage(d: &ItemData) -> ItemDef {
    ItemDef {
        carried: Carried {
            damage: int(d, "bonus_damage"),
            ..NOTHING
        },
        ..from(d)
    }
}

/// A stat item of the bracer's family: five of its attribute, two of the others.
const fn bracer_kin(d: &ItemData, which: Attribute, five: &str, two: &str) -> Attributes {
    points_with(which, int(d, five), int(d, two))
}

/// Every item, each its script's row and what bota does with it.
pub(crate) static ITEM_ROWS: &[ItemDef] = &[
    ItemDef {
        limits: ITEM_ELDWURMS_EDDA.limits,
        ..from(&ITEM_ELDWURMS_EDDA)
    },
    carried(
        &ITEM_BOOTS,
        Carried {
            move_speed: int(&ITEM_BOOTS, "bonus_movement_speed"),
            ..NOTHING
        },
    ),
    ItemDef {
        aim: Some(Aim::Unit),
        spends: Spends::One,
        effect: UseSpec::Mend(mend(
            &ITEM_CLARITY,
            Pool::Mana,
            "mana_regen",
            "buff_duration",
            false,
        )),
        // Dota's `ShowGiveIndicatorOnTargetCast` and its unit target: cast on an allied hero the drink is the ally's.
        ally: Some(AllyUse::Effect { percent: 100 }),
        ..from(&ITEM_CLARITY)
    },
    ItemDef {
        aim: Some(Aim::Unit),
        spends: Spends::One,
        effect: UseSpec::Mend(mend(
            &ITEM_FLASK,
            Pool::Health,
            "health_regen",
            "buff_duration",
            false,
        )),
        // "Heals for half the amount per second when cast on an ally" (the item's tooltip): bota's own 50.
        ally: Some(AllyUse::Effect { percent: 50 }),
        ..from(&ITEM_FLASK)
    },
    ItemDef {
        // One planting: the planted branch is gone.
        charges: 1,
        carried: Carried {
            attributes: Attributes::all(int(&ITEM_BRANCHES, "bonus_all_stats")),
            ..NOTHING
        },
        aim: Some(Aim::Point),
        spends: Spends::One,
        effect: UseSpec::PlantTree {
            ticks: ticks(&ITEM_BRANCHES, "tree_duration"),
        },
        ..from(&ITEM_BRANCHES)
    },
    ItemDef {
        aim: Some(Aim::Point),
        spends: Spends::One,
        effect: UseSpec::Ward {
            units: &crate::OBSERVER_WARDS,
            ticks: ticks(&ITEM_WARD_OBSERVER, "lifetime"),
        },
        // "Hold Control to give one Observer Ward to an allied hero".
        ally: Some(AllyUse::Give { item: None }),
        ..from(&ITEM_WARD_OBSERVER)
    },
    ItemDef {
        carried: Carried {
            damage_to_creeps: int(&ITEM_QUELLING_BLADE, "damage_bonus"),
            ..NOTHING
        },
        ranged: Some(Carried {
            damage_to_creeps: int(&ITEM_QUELLING_BLADE, "damage_bonus_ranged"),
            ..NOTHING
        }),
        aim: Some(Aim::Tree),
        effect: UseSpec::FellTree,
        ..from(&ITEM_QUELLING_BLADE)
    },
    ItemDef {
        aim: Some(Aim::Point),
        spends: Spends::One,
        effect: UseSpec::Ward {
            units: &crate::SENTRY_WARDS,
            ticks: ticks(&ITEM_WARD_SENTRY, "lifetime"),
        },
        // "Hold Control to give one Sentry Ward to an allied hero".
        ally: Some(AllyUse::Give { item: None }),
        ..from(&ITEM_WARD_SENTRY)
    },
    ItemDef {
        aim: Some(Aim::Tree),
        spends: Spends::One,
        effect: UseSpec::Mend(mend(
            &ITEM_TANGO,
            Pool::Health,
            "health_regen",
            "buff_duration",
            true,
        )),
        // Cast on an allied hero it "gives them one Tango": a Tango (Shared).
        ally: Some(AllyUse::Give {
            item: Some(ItemId::TANGO_SHARED),
        }),
        ..from(&ITEM_TANGO)
    },
    // Town Portal Scroll: also the official patch notes 7.33 to 7.41f and Liquipedia's *Town
    // Portal Scroll* (read 2026-10-11). A stack's charges are a byte here, more than a match buys.
    ItemDef {
        shared_wait: true,
        aim: Some(Aim::Building),
        effect: UseSpec::Teleport(Scroll {
            min_distance: int(&ITEM_TPSCROLL, "minimum_distance"),
            max_distance: int(&ITEM_TPSCROLL, "maximum_distance"),
            sight_radius: int(&ITEM_TPSCROLL, "vision_radius"),
        }),
        ..from(&ITEM_TPSCROLL)
    },
    carried(
        &ITEM_CIRCLET,
        Carried {
            attributes: Attributes::all(int(&ITEM_CIRCLET, "bonus_all_stats")),
            ..NOTHING
        },
    ),
    attribute(&ITEM_GAUNTLETS, Attribute::Strength, "bonus_strength"),
    attribute(&ITEM_SLIPPERS, Attribute::Agility, "bonus_agility"),
    attribute(&ITEM_MANTLE, Attribute::Intelligence, "bonus_intellect"),
    attribute(
        &ITEM_BELT_OF_STRENGTH,
        Attribute::Strength,
        "bonus_strength",
    ),
    attribute(&ITEM_BOOTS_OF_ELVES, Attribute::Agility, "bonus_agility"),
    attribute(&ITEM_ROBE, Attribute::Intelligence, "bonus_intellect"),
    attribute(&ITEM_OGRE_AXE, Attribute::Strength, "bonus_strength"),
    attribute(&ITEM_BLADE_OF_ALACRITY, Attribute::Agility, "bonus_agility"),
    attribute(
        &ITEM_STAFF_OF_WIZARDRY,
        Attribute::Intelligence,
        "bonus_intellect",
    ),
    carried(
        &ITEM_GLOVES,
        Carried {
            attack_speed: int(&ITEM_GLOVES, "bonus_attack_speed"),
            ..NOTHING
        },
    ),
    damage(&ITEM_BLADES_OF_ATTACK),
    damage(&ITEM_BROADSWORD),
    carried(
        &ITEM_QUARTERSTAFF,
        Carried {
            damage: int(&ITEM_QUARTERSTAFF, "bonus_damage"),
            attack_speed: int(&ITEM_QUARTERSTAFF, "bonus_speed"),
            ..NOTHING
        },
    ),
    carried(
        &ITEM_RING_OF_PROTECTION,
        Carried {
            armor: armor(&ITEM_RING_OF_PROTECTION, "bonus_armor"),
            ..NOTHING
        },
    ),
    carried(
        &ITEM_CHAINMAIL,
        Carried {
            armor: armor(&ITEM_CHAINMAIL, "bonus_armor"),
            ..NOTHING
        },
    ),
    carried(
        &ITEM_RING_OF_REGEN,
        Carried {
            hp_regen: regen(&ITEM_RING_OF_REGEN, "bonus_health_regen"),
            ..NOTHING
        },
    ),
    carried(
        &ITEM_SOBI_MASK,
        Carried {
            mana_regen: regen(&ITEM_SOBI_MASK, "bonus_mana_regen"),
            ..NOTHING
        },
    ),
    carried(
        &ITEM_VITALITY_BOOSTER,
        Carried {
            hp: int(&ITEM_VITALITY_BOOSTER, "bonus_health"),
            ..NOTHING
        },
    ),
    carried(
        &ITEM_ENERGY_BOOSTER,
        Carried {
            mana: int(&ITEM_ENERGY_BOOSTER, "bonus_mana"),
            ..NOTHING
        },
    ),
    // Power Treads are built three ways, `item_recipe_power_treads` requirements 01, 04 and 06:
    // a Belt sets them to strength, a Robe to intelligence, a Band to agility.
    ItemDef {
        mode: Some(Attribute::Strength),
        mode_bonus: int(&ITEM_POWER_TREADS, "bonus_stat"),
        alternatives: &[
            Recipe {
                parts: ITEM_POWER_TREADS.builds[1],
                by_charges: false,
                mode: Some(Attribute::Intelligence),
            },
            Recipe {
                parts: ITEM_POWER_TREADS.builds[2],
                by_charges: false,
                mode: Some(Attribute::Agility),
            },
        ],
        carried: Carried {
            move_speed: int(&ITEM_POWER_TREADS, "bonus_movement_speed_melee"),
            attack_speed: int(&ITEM_POWER_TREADS, "bonus_attack_speed"),
            ..NOTHING
        },
        ranged: Some(Carried {
            move_speed: int(&ITEM_POWER_TREADS, "bonus_movement_speed_ranged"),
            attack_speed: int(&ITEM_POWER_TREADS, "bonus_attack_speed"),
            ..NOTHING
        }),
        aim: Some(Aim::Own),
        immediate: true,
        effect: UseSpec::SwitchMode,
        ..from(&ITEM_POWER_TREADS)
    },
    ItemDef {
        carried: Carried {
            move_speed: int(&ITEM_PHASE_BOOTS, "bonus_movement_speed_melee"),
            damage: int(&ITEM_PHASE_BOOTS, "bonus_damage"),
            armor: armor(&ITEM_PHASE_BOOTS, "bonus_armor"),
            ..NOTHING
        },
        ranged: Some(Carried {
            move_speed: int(&ITEM_PHASE_BOOTS, "bonus_movement_speed_ranged"),
            damage: int(&ITEM_PHASE_BOOTS, "bonus_damage"),
            armor: armor(&ITEM_PHASE_BOOTS, "bonus_armor"),
            ..NOTHING
        }),
        aim: Some(Aim::Own),
        ignores_channel: true,
        effect: UseSpec::Phase {
            pct: int(&ITEM_PHASE_BOOTS, "phase_movement_speed"),
            ranged_pct: int(&ITEM_PHASE_BOOTS, "phase_movement_speed_range"),
            ticks: ticks(&ITEM_PHASE_BOOTS, "phase_duration"),
        },
        ..from(&ITEM_PHASE_BOOTS)
    },
    ItemDef {
        breaks_on_damage: ticks(&ITEM_BLINK, "blink_damage_cooldown"),
        aim: Some(Aim::Point),
        effect: UseSpec::Blink {
            range: int(&ITEM_BLINK, "blink_range"),
            on_land: None,
        },
        ..from(&ITEM_BLINK)
    },
    carried(
        &ITEM_BRACER,
        Carried {
            attributes: bracer_kin(
                &ITEM_BRACER,
                Attribute::Strength,
                "bonus_strength",
                "bonus_agility",
            ),
            hp: int(&ITEM_BRACER, "bonus_health"),
            hp_regen: regen(&ITEM_BRACER, "bonus_health_regen"),
            ..NOTHING
        },
    ),
    carried(
        &ITEM_WRAITH_BAND,
        Carried {
            attributes: bracer_kin(
                &ITEM_WRAITH_BAND,
                Attribute::Agility,
                "bonus_agility",
                "bonus_strength",
            ),
            attack_speed: int(&ITEM_WRAITH_BAND, "bonus_attack_speed"),
            armor: armor(&ITEM_WRAITH_BAND, "bonus_armor"),
            ..NOTHING
        },
    ),
    carried(
        &ITEM_NULL_TALISMAN,
        Carried {
            attributes: bracer_kin(
                &ITEM_NULL_TALISMAN,
                Attribute::Intelligence,
                "bonus_intellect",
                "bonus_strength",
            ),
            mana_regen: regen(&ITEM_NULL_TALISMAN, "bonus_mana_regen"),
            mana: int(&ITEM_NULL_TALISMAN, "bonus_mana"),
            ..NOTHING
        },
    ),
    ItemDef {
        cast_charges: byte(&ITEM_MAGIC_STICK, "max_charges"),
        aim: Some(Aim::Own),
        spends: Spends::All,
        effect: UseSpec::Restore {
            hp_per_charge: int(&ITEM_MAGIC_STICK, "restore_per_charge"),
            mana_per_charge: int(&ITEM_MAGIC_STICK, "restore_per_charge"),
            charge_radius: int(&ITEM_MAGIC_STICK, "charge_radius"),
        },
        ..from(&ITEM_MAGIC_STICK)
    },
    ItemDef {
        cast_charges: byte(&ITEM_MAGIC_WAND, "max_charges"),
        carried: Carried {
            attributes: Attributes::all(int(&ITEM_MAGIC_WAND, "bonus_all_stats")),
            ..NOTHING
        },
        aim: Some(Aim::Own),
        spends: Spends::All,
        effect: UseSpec::Restore {
            hp_per_charge: int(&ITEM_MAGIC_WAND, "restore_per_charge"),
            mana_per_charge: int(&ITEM_MAGIC_WAND, "restore_per_charge"),
            charge_radius: int(&ITEM_MAGIC_WAND, "charge_radius"),
        },
        ..from(&ITEM_MAGIC_WAND)
    },
    // Retired: Phase Boots build of their parts alone since Dota made the recipe free. The id
    // keeps its place.
    from(&ITEM_RECIPE_PHASE_BOOTS),
    from(&ITEM_RECIPE_BRACER),
    from(&ITEM_RECIPE_WRAITH_BAND),
    from(&ITEM_RECIPE_NULL_TALISMAN),
    from(&ITEM_RECIPE_MAGIC_WAND),
    ItemDef {
        carried: Carried {
            hp_regen: regen(&ITEM_ENCHANTED_MANGO, "hp_regen"),
            ..NOTHING
        },
        aim: Some(Aim::Own),
        spends: Spends::One,
        mana_deficit: true,
        // "Hold Control to use on a nearby allied hero", within the script's 400.
        ally: Some(AllyUse::Effect { percent: 100 }),
        effect: UseSpec::Replenish {
            mana: int(&ITEM_ENCHANTED_MANGO, "replenish_amount"),
        },
        ..from(&ITEM_ENCHANTED_MANGO)
    },
    attribute(&ITEM_EAGLE, Attribute::Agility, "bonus_agility"),
    damage(&ITEM_CLAYMORE),
    carried(
        &ITEM_TALISMAN_OF_EVASION,
        Carried {
            evasion: odds(&ITEM_TALISMAN_OF_EVASION, "bonus_evasion"),
            ..NOTHING
        },
    ),
    carried(
        &ITEM_BUTTERFLY,
        Carried {
            attributes: points(Attribute::Agility, int(&ITEM_BUTTERFLY, "bonus_agility")),
            damage: int(&ITEM_BUTTERFLY, "bonus_damage"),
            attack_speed: int(&ITEM_BUTTERFLY, "bonus_attack_speed"),
            evasion: odds(&ITEM_BUTTERFLY, "bonus_evasion"),
            ..NOTHING
        },
    ),
    ItemDef {
        carried: Carried {
            pierce: odds(&ITEM_JAVELIN, "bonus_chance"),
            pierce_damage: int(&ITEM_JAVELIN, "bonus_chance_damage"),
            ..NOTHING
        },
        pierce_uses_potency: ITEM_JAVELIN.potent("bonus_chance"),
        ..from(&ITEM_JAVELIN)
    },
    damage(&ITEM_DEMON_EDGE),
    carried(
        &ITEM_BLITZ_KNUCKLES,
        Carried {
            attack_speed: int(&ITEM_BLITZ_KNUCKLES, "bonus_attack_speed"),
            ..NOTHING
        },
    ),
    from(&ITEM_RECIPE_MONKEY_KING_BAR),
    ItemDef {
        carried: Carried {
            damage: int(&ITEM_MONKEY_KING_BAR, "bonus_damage"),
            attack_speed: int(&ITEM_MONKEY_KING_BAR, "bonus_attack_speed"),
            pierce: odds(&ITEM_MONKEY_KING_BAR, "bonus_chance"),
            pierce_damage: int(&ITEM_MONKEY_KING_BAR, "bonus_chance_damage"),
            pierce_unique: true,
            ..NOTHING
        },
        pierce_uses_potency: ITEM_MONKEY_KING_BAR.potent("bonus_chance"),
        ..from(&ITEM_MONKEY_KING_BAR)
    },
    // Wind Lace and Blood Grenade: also Liquipedia's *Blood Grenade* and *Movement Speed*.
    carried(
        &ITEM_WIND_LACE,
        Carried {
            lace_speed: int(&ITEM_WIND_LACE, "movement_speed"),
            ..NOTHING
        },
    ),
    ItemDef {
        carried: Carried {
            hp: int(&ITEM_BLOOD_GRENADE, "bonus_health"),
            ..NOTHING
        },
        aim: Some(Aim::Point),
        spends: Spends::One,
        effect: UseSpec::Grenade(Grenade {
            speed: int(&ITEM_BLOOD_GRENADE, "speed"),
            radius: int(&ITEM_BLOOD_GRENADE, "radius"),
            impact_damage: int(&ITEM_BLOOD_GRENADE, "impact_damage"),
            damage_per_second: int(&ITEM_BLOOD_GRENADE, "damage_over_time"),
            slow_pct: -int(&ITEM_BLOOD_GRENADE, "movespeed_slow"),
            // And the tick of its last beat, so that beat lands before it lifts.
            debuff_ticks: ticks(&ITEM_BLOOD_GRENADE, "debuff_duration") + 1,
        }),
        ..from(&ITEM_BLOOD_GRENADE)
    },
    // Ward Dispenser: also Liquipedia's *Observer and Sentry Wards*. It is made of the wards a
    // seat holds (one Observer and one Sentry Ward are the recipe; the item keeps the count of
    // each), is never sold, and plants the kind it is switched to by the entry of that ward.
    ItemDef {
        charges: 1,
        components: &[],
        aim: Some(Aim::Point),
        effect: UseSpec::Dispense,
        // "Hold Control to give one ward to an allied hero": the kind it is switched to.
        ally: Some(AllyUse::Give { item: None }),
        ..from(&ITEM_WARD_DISPENSER)
    },
    // Tango (Shared): `item_tango_single`, the Tango a Tango cast on an allied hero leaves. Its
    // 3.5 health a second is 7.40's (Liquipedia's *Tango*), and it is gone `duration_to_use`
    // after it is made. Never bought, never sold.
    ItemDef {
        aim: Some(Aim::Tree),
        spends: Spends::One,
        effect: UseSpec::Mend(mend(
            &ITEM_TANGO_SINGLE,
            Pool::Health,
            "health_regen",
            "buff_duration",
            true,
        )),
        lifetime: ticks(&ITEM_TANGO_SINGLE, "duration_to_use"),
        ..from(&ITEM_TANGO_SINGLE)
    },
    // Bottle: also Liquipedia's *Bottle* and the rune rules of `rune.rs`. Three charges kept (an
    // empty one stays, to be filled at the fountain), used beside whatever the body is doing, on
    // its user or an allied hero in reach; it keeps a rune its holder takes.
    ItemDef {
        aim: Some(Aim::Own),
        spends: Spends::One,
        immediate: true,
        kept_empty: true,
        ally_target: true,
        effect: UseSpec::Bottle(Drink {
            health: int(&ITEM_BOTTLE, "health_restore"),
            mana: int(&ITEM_BOTTLE, "mana_restore"),
            ticks: ticks(&ITEM_BOTTLE, "restore_time"),
            range: ITEM_BOTTLE.cast_range,
        }),
        ..from(&ITEM_BOTTLE)
    },
    // The lotuses: also Liquipedia's *Healing Lotus* (`lotus.rs` names the sources). A Lotus Pool
    // grows them; none is sold. Eaten at once beside whatever the body is doing, one charge each,
    // on the user or on an allied hero in reach, one wait of five seconds shared by the three
    // kinds. Each is built by charges as the script's recipes say (`ItemRecipeConsumesCharges`):
    // three Healing Lotuses make a Great one, two Great ones a Greater one.
    lotus(&ITEM_FAMANGO),
    lotus(&ITEM_GREAT_FAMANGO),
    lotus(&ITEM_GREATER_FAMANGO),
    // Cheese: eaten at once by its holder alone. Roshan drops it; where it comes from is not
    // this table's.
    ItemDef {
        aim: Some(Aim::Own),
        spends: Spends::One,
        immediate: true,
        effect: UseSpec::Eat {
            health: int(&ITEM_CHEESE, "health_restore"),
            mana: int(&ITEM_CHEESE, "mana_restore"),
        },
        ..from(&ITEM_CHEESE)
    },
    // Royale with Cheese (shown as Block of Cheese): built, with no recipe scroll, when a bag holds
    // three Greater Healing Lotuses and a Cheese (Liquipedia, *Block of Cheese*, since 7.33; the
    // script has no recipe for it). Eaten at once by its holder alone. Its damage barrier (shield
    // 500, regeneration 100 a second) is not modelled yet.
    ItemDef {
        aim: Some(Aim::Own),
        spends: Spends::One,
        immediate: true,
        charge_recipes: &[&[
            ItemId::GREATER_HEALING_LOTUS,
            ItemId::GREATER_HEALING_LOTUS,
            ItemId::GREATER_HEALING_LOTUS,
            ItemId::CHEESE,
        ]],
        effect: UseSpec::Eat {
            health: int(&ITEM_ROYALE_WITH_CHEESE, "health_restore"),
            mana: int(&ITEM_ROYALE_WITH_CHEESE, "mana_restore"),
        },
        ..from(&ITEM_ROYALE_WITH_CHEESE)
    },
    // The basic shop's stat items: what each adds and nothing else.
    carried(
        &ITEM_CROWN,
        Carried {
            attributes: Attributes::all(int(&ITEM_CROWN, "bonus_all_stats")),
            ..NOTHING
        },
    ),
    carried(
        &ITEM_DIADEM,
        Carried {
            attributes: Attributes::all(int(&ITEM_DIADEM, "bonus_all_stats")),
            ..NOTHING
        },
    ),
    carried(
        &ITEM_SPLINTMAIL,
        Carried {
            armor: armor(&ITEM_SPLINTMAIL, "bonus_armor"),
            ..NOTHING
        },
    ),
    carried(
        &ITEM_HELM_OF_IRON_WILL,
        Carried {
            armor: armor(&ITEM_HELM_OF_IRON_WILL, "bonus_armor"),
            hp_regen: regen(&ITEM_HELM_OF_IRON_WILL, "bonus_regen"),
            ..NOTHING
        },
    ),
    damage(&ITEM_MITHRIL_HAMMER),
    carried(
        &ITEM_FLUFFY_HAT,
        Carried {
            hp: int(&ITEM_FLUFFY_HAT, "bonus_health"),
            ..NOTHING
        },
    ),
    carried(
        &ITEM_WIZARD_HAT,
        Carried {
            mana: int(&ITEM_WIZARD_HAT, "bonus_mana"),
            ..NOTHING
        },
    ),
    carried(
        &ITEM_RING_OF_HEALTH,
        Carried {
            hp_regen: regen(&ITEM_RING_OF_HEALTH, "bonus_health_regen"),
            ..NOTHING
        },
    ),
    carried(
        &ITEM_VOID_STONE,
        Carried {
            mana_regen: regen(&ITEM_VOID_STONE, "bonus_mana_regen"),
            ..NOTHING
        },
    ),
    carried(
        &ITEM_PLATEMAIL,
        Carried {
            armor: armor(&ITEM_PLATEMAIL, "bonus_armor"),
            ..NOTHING
        },
    ),
    carried(
        &ITEM_RING_OF_TARRASQUE,
        Carried {
            hp_regen: regen(&ITEM_RING_OF_TARRASQUE, "bonus_health_regen"),
            ..NOTHING
        },
    ),
    carried(
        &ITEM_TIARA_OF_SELEMENE,
        Carried {
            mana_regen: regen(&ITEM_TIARA_OF_SELEMENE, "bonus_mana_regen"),
            ..NOTHING
        },
    ),
    carried(
        &ITEM_HYPERSTONE,
        Carried {
            attack_speed: int(&ITEM_HYPERSTONE, "bonus_attack_speed"),
            ..NOTHING
        },
    ),
    carried(
        &ITEM_POINT_BOOSTER,
        Carried {
            hp: int(&ITEM_POINT_BOOSTER, "bonus_health"),
            mana: int(&ITEM_POINT_BOOSTER, "bonus_mana"),
            ..NOTHING
        },
    ),
    damage(&ITEM_RELIC),
    attribute(&ITEM_REAVER, Attribute::Strength, "bonus_strength"),
    attribute(
        &ITEM_MYSTIC_STAFF,
        Attribute::Intelligence,
        "bonus_intellect",
    ),
    carried(
        &ITEM_ULTIMATE_ORB,
        Carried {
            attributes: Attributes::all(int(&ITEM_ULTIMATE_ORB, "bonus_all_stats")),
            ..NOTHING
        },
    ),
    // Shawl and Cloak: magic resistance, stacking as Dota's does (the items' notes: "Stacks
    // multiplicatively with other sources of magic resistance").
    carried(
        &ITEM_SHAWL,
        Carried {
            magic_resist_bp: magic_resist(&ITEM_SHAWL, "bonus_magical_armor"),
            ..NOTHING
        },
    ),
    carried(
        &ITEM_CLOAK,
        Carried {
            magic_resist_bp: magic_resist(&ITEM_CLOAK, "bonus_magical_armor"),
            ..NOTHING
        },
    ),
    // Morbid Mask: also Liquipedia's *Lifesteal* (7.38: lifesteal heals off physical attack
    // damage alone, and less off what is no hero).
    carried(
        &ITEM_LIFESTEAL,
        Carried {
            lifesteal_pct: int(&ITEM_LIFESTEAL, "lifesteal_percent"),
            ..NOTHING
        },
    ),
    carried(
        &ITEM_VOODOO_MASK,
        Carried {
            spell_lifesteal_pct: int(&ITEM_VOODOO_MASK, "spell_lifesteal"),
            ..NOTHING
        },
    ),
    // Faerie Fire: eaten at once by its holder alone (no target), for health; its damage while
    // carried.
    ItemDef {
        carried: Carried {
            damage: int(&ITEM_FAERIE_FIRE, "bonus_damage"),
            ..NOTHING
        },
        aim: Some(Aim::Own),
        spends: Spends::One,
        immediate: true,
        effect: UseSpec::Eat {
            health: int(&ITEM_FAERIE_FIRE, "hp_restore"),
            mana: 0,
        },
        ..from(&ITEM_FAERIE_FIRE)
    },
    // Orb of Blight (`item_blight_stone`): Lesser Corruption, the armor its carrier's attacks take
    // off.
    ItemDef {
        on_attack: Some(OnAttack {
            effect: EffectId::CORRUPTION,
            ticks: ticks(&ITEM_BLIGHT_STONE, "corruption_duration"),
            armor: armor_taken(&ITEM_BLIGHT_STONE, "corruption_armor"),
            dps: 0,
            beat_ticks: 0,
            slow_pct: 0,
            ranged_slow_pct: 0,
            restoration_cut_pct: 0,
            // Liquipedia, Orb of Blight: it affects "Allied units", "Buildings", "Ward-type units".
            affects: Affects::Everything,
            pierces_immunity: pierces_immunity(&ITEM_BLIGHT_STONE),
            by_illusions: true,
            armor_uses_potency: ITEM_BLIGHT_STONE.potent("corruption_armor"),
            ..OnAttack::PLAIN
        }),
        ..from(&ITEM_BLIGHT_STONE)
    },
    // Orb of Venom: Poison Attack, at most once each `AbilityCooldown`, decided as the attack is
    // let go (Dota 7.38: "Poison Attack now has a 9s cooldown").
    ItemDef {
        on_attack: Some(OnAttack {
            effect: EffectId::POISON_ATTACK,
            ticks: ticks(&ITEM_ORB_OF_VENOM, "poison_duration"),
            dps: int(&ITEM_ORB_OF_VENOM, "damage"),
            beat_ticks: ticks(&ITEM_ORB_OF_VENOM, "tick_interval"),
            affects: Affects::EnemyHeroes,
            pierces_immunity: pierces_immunity(&ITEM_ORB_OF_VENOM),
            ..OnAttack::PLAIN
        }),
        ..from(&ITEM_ORB_OF_VENOM)
    },
    // Orb of Frost: Frost, a slow by the struck's attack and a cut of its Health Restoration (Dota
    // 7.39: "now reduces Health Restoration"; 7.41: "Now also modifies incoming healing").
    ItemDef {
        on_attack: Some(OnAttack {
            effect: EffectId::FROST,
            ticks: ticks(&ITEM_ORB_OF_FROST, "duration"),
            armor: Fixed::ZERO,
            dps: 0,
            beat_ticks: 0,
            slow_pct: -int(&ITEM_ORB_OF_FROST, "slow_melee"),
            ranged_slow_pct: -int(&ITEM_ORB_OF_FROST, "slow_ranged"),
            restoration_cut_pct: int(&ITEM_ORB_OF_FROST, "heal_reduction"),
            // Frost affects enemy units and excludes buildings, wards and couriers.
            affects: Affects::EnemyUnits,
            // 7.42 makes the passive pierce. Its item script leaves spell immunity unspecified.
            pierces_immunity: true,
            by_illusions: true,
            armor_uses_potency: false,
            melee_slow_uses_potency: ITEM_ORB_OF_FROST.potent("slow_melee"),
            ranged_slow_uses_potency: ITEM_ORB_OF_FROST.potent("slow_ranged"),
            restoration_uses_potency: ITEM_ORB_OF_FROST.potent("heal_reduction"),
            ..OnAttack::PLAIN
        }),
        ..from(&ITEM_ORB_OF_FROST)
    },
    ItemDef {
        limits: ITEM_AEGIS.limits,
        // Valve 2012-03-22: couriers cannot pick up Aegis; this is an engine rule.
        pickup: crate::PickupEligibility::RealHero,
        public_loot: true,
        pickup_lifetime: ticks(&ITEM_AEGIS, "disappear_time"),
        reincarnation: Some(ticks(&ITEM_AEGIS, "reincarnate_time")),
        // The script has no recovery values. Aegis, Reincarnation documents full
        // maximum-pool recovery over five seconds, dispelled by other players' damage.
        expiry_recovery: Some(crate::Recovery {
            ticks: 5 * rules::TICKS_PER_SECOND,
            health_pct: 20,
            mana_pct: 20,
        }),
        ..from(&ITEM_AEGIS)
    },
    ItemDef {
        limits: ITEM_REFRESHER_SHARD.limits,
        shared_wait: true,
        cooldown_in_inventory: ITEM_REFRESHER_SHARD.cooldown_in_inventory,
        aim: Some(Aim::Own),
        spends: Spends::One,
        immediate: true,
        effect: UseSpec::Refresh {
            items: int(&ITEM_REFRESHER_SHARD, "refresh_items") != 0,
        },
        ..from(&ITEM_REFRESHER_SHARD)
    },
    ItemDef {
        public_placement: true,
        aim: Some(Aim::Point),
        charges: 1,
        spends: Spends::One,
        effect: UseSpec::Ward {
            units: &crate::BANNER_WARDS,
            ticks: ticks(&ITEM_ROSHANS_BANNER, "duration"),
        },
        limits: ITEM_ROSHANS_BANNER.limits,
        ..from(&ITEM_ROSHANS_BANNER)
    },
    // Infused Raindrops: Magical Damage Block, a charge and its cooldown a block; its charges
    // spent, it is gone. Its mana regeneration while carried.
    ItemDef {
        carried: Carried {
            mana_regen: regen(&ITEM_INFUSED_RAINDROP, "mana_regen"),
            ..NOTHING
        },
        magic_block: Some(MagicBlock {
            amount: int(&ITEM_INFUSED_RAINDROP, "magic_damage_block"),
            min_damage: int(&ITEM_INFUSED_RAINDROP, "min_damage"),
        }),
        ..from(&ITEM_INFUSED_RAINDROP)
    },
    // Ghost Scepter: its attributes, and Ghost Form, ethereal for a while at once and breaking no
    // order (`DOTA_ABILITY_BEHAVIOR_IMMEDIATE`). It shares its ethereal cooldown
    // (`AbilitySharedCooldown`) with Ethereal Blade and Crella's Crozier through the catalogue's
    // wait groups: using one puts the others carried on the same wait.
    ItemDef {
        carried: Carried {
            attributes: Attributes::all(int(&ITEM_GHOST, "bonus_all_stats")),
            ..NOTHING
        },
        aim: Some(Aim::Own),
        immediate: true,
        effect: UseSpec::Ethereal {
            ticks: ticks(&ITEM_GHOST, "duration"),
            // "30% more vulnerable to magic damage", written as -30.
            magic_pct: -int(&ITEM_GHOST, "extra_spell_damage_percent"),
        },
        ..from(&ITEM_GHOST)
    },
    // Chasm Stone: its AoE bonus, the best of several carried counting.
    carried(
        &ITEM_CHASM_STONE,
        Carried {
            aoe_bonus: int(&ITEM_CHASM_STONE, "aoe_bonus"),
            hp: int(&ITEM_CHASM_STONE, "bonus_health"),
            ..NOTHING
        },
    ),
    // Upgrades that carry stats and nothing else, built of their parts as the install says.
    carried(
        &ITEM_OBLIVION_STAFF,
        Carried {
            attributes: points(
                Attribute::Intelligence,
                int(&ITEM_OBLIVION_STAFF, "bonus_intellect"),
            ),
            attack_speed: int(&ITEM_OBLIVION_STAFF, "bonus_attack_speed"),
            mana_regen: regen(&ITEM_OBLIVION_STAFF, "bonus_mana_regen"),
            ..NOTHING
        },
    ),
    carried(
        &ITEM_PERS,
        Carried {
            hp_regen: regen(&ITEM_PERS, "bonus_health_regen"),
            mana_regen: regen(&ITEM_PERS, "bonus_mana_regen"),
            ..NOTHING
        },
    ),
    carried(
        &ITEM_SOUL_BOOSTER,
        Carried {
            hp: int(&ITEM_SOUL_BOOSTER, "bonus_health"),
            mana: int(&ITEM_SOUL_BOOSTER, "bonus_mana"),
            ..NOTHING
        },
    ),
    from(&ITEM_RECIPE_FALCON_BLADE),
    carried(
        &ITEM_FALCON_BLADE,
        Carried {
            hp: int(&ITEM_FALCON_BLADE, "bonus_health"),
            mana_regen: regen(&ITEM_FALCON_BLADE, "bonus_mana_regen"),
            damage: int(&ITEM_FALCON_BLADE, "bonus_damage"),
            ..NOTHING
        },
    ),
    from(&ITEM_RECIPE_YASHA),
    // Yasha: its movement speed counts once with what is built of it (`lineage`).
    carried(
        &ITEM_YASHA,
        Carried {
            attributes: points(Attribute::Agility, int(&ITEM_YASHA, "bonus_agility")),
            attack_speed: int(&ITEM_YASHA, "bonus_attack_speed"),
            move_speed_pct: int(&ITEM_YASHA, "movement_speed_percent_bonus"),
            ..NOTHING
        },
    ),
    from(&ITEM_RECIPE_SANGE),
    // Sange: its slow resistance and Health Restoration count once with what is built of it.
    carried(
        &ITEM_SANGE,
        Carried {
            attributes: points(Attribute::Strength, int(&ITEM_SANGE, "bonus_strength")),
            slow_resist_bp: bp(&ITEM_SANGE, "slow_resistance"),
            restoration_amp_bp: bp(&ITEM_SANGE, "hp_regen_amp"),
            ..NOTHING
        },
    ),
    from(&ITEM_RECIPE_KAYA),
    // Kaya: its spell and mana regeneration amplifications count once with what is built of it.
    carried(
        &ITEM_KAYA,
        Carried {
            attributes: points(Attribute::Intelligence, int(&ITEM_KAYA, "bonus_intellect")),
            spell_amp_pct: int(&ITEM_KAYA, "spell_amp"),
            mana_regen_amp_pct: int(&ITEM_KAYA, "mana_regen_multiplier"),
            ..NOTHING
        },
    ),
    // The three pairs: each holds the stats of the two it is built of, a lineage with each.
    ItemDef {
        carried: sange_and_yasha("movement_speed_percent_bonus_melee"),
        ranged: Some(sange_and_yasha("movement_speed_percent_bonus")),
        ..from(&ITEM_SANGE_AND_YASHA)
    },
    ItemDef {
        carried: Carried {
            attributes: Attributes {
                strength: Fixed::from_int(int(&ITEM_KAYA_AND_SANGE, "bonus_strength")),
                agility: Fixed::ZERO,
                intelligence: Fixed::from_int(int(&ITEM_KAYA_AND_SANGE, "bonus_intellect")),
            },
            slow_resist_bp: bp(&ITEM_KAYA_AND_SANGE, "slow_resistance"),
            restoration_amp_bp: bp(&ITEM_KAYA_AND_SANGE, "hp_regen_amp"),
            spell_amp_pct: int(&ITEM_KAYA_AND_SANGE, "spell_amp"),
            mana_regen_amp_pct: int(&ITEM_KAYA_AND_SANGE, "mana_regen_multiplier"),
            mana_cost_cut_bp: bp(&ITEM_KAYA_AND_SANGE, "manacost_reduction"),
            ..NOTHING
        },
        ..from(&ITEM_KAYA_AND_SANGE)
    },
    ItemDef {
        carried: yasha_and_kaya("movement_speed_percent_bonus_melee"),
        ranged: Some(yasha_and_kaya("movement_speed_percent_bonus")),
        ..from(&ITEM_YASHA_AND_KAYA)
    },
    from(&ITEM_RECIPE_AETHER_LENS),
    // Aether Lens: every cast of its carrier's reaches further, the best of several counting.
    carried(
        &ITEM_AETHER_LENS,
        Carried {
            mana: int(&ITEM_AETHER_LENS, "bonus_mana"),
            mana_regen: regen(&ITEM_AETHER_LENS, "bonus_mana_regen"),
            cast_range_bonus: int(&ITEM_AETHER_LENS, "cast_range_bonus"),
            ..NOTHING
        },
    ),
    from(&ITEM_RECIPE_OCTARINE_CORE),
    // Octarine Core: a cut of every cooldown, the best of several counting.
    carried(
        &ITEM_OCTARINE_CORE,
        Carried {
            hp: int(&ITEM_OCTARINE_CORE, "bonus_health"),
            mana: int(&ITEM_OCTARINE_CORE, "bonus_mana"),
            mana_regen: regen(&ITEM_OCTARINE_CORE, "bonus_mana_regen"),
            cooldown_cut_bp: bp(&ITEM_OCTARINE_CORE, "bonus_cooldown"),
            ..NOTHING
        },
    ),
    from(&ITEM_RECIPE_DRAGON_LANCE),
    // Dragon Lance: attack range for a ranged carrier (`base_attack_range`) and for a melee one
    // (`base_attack_range_melee`), the best of several counting.
    ItemDef {
        carried: Carried {
            attributes: Attributes {
                strength: Fixed::from_int(int(&ITEM_DRAGON_LANCE, "bonus_strength")),
                agility: Fixed::from_int(int(&ITEM_DRAGON_LANCE, "bonus_agility")),
                intelligence: Fixed::ZERO,
            },
            melee_range: int(&ITEM_DRAGON_LANCE, "base_attack_range_melee"),
            ranged_range: int(&ITEM_DRAGON_LANCE, "base_attack_range"),
            ..NOTHING
        },
        ..from(&ITEM_DRAGON_LANCE)
    },
    from(&ITEM_RECIPE_HEART),
    // Heart of Tarrasque: a share of the maximum health and of the missing health regenerated.
    carried(
        &ITEM_HEART,
        Carried {
            attributes: points(Attribute::Strength, int(&ITEM_HEART, "bonus_strength")),
            max_hp_regen_bp: hundredths_bp(&ITEM_HEART, "hp_regen"),
            missing_hp_regen_bp: hundredths_bp(&ITEM_HEART, "missing_health_regen"),
            ..NOTHING
        },
    ),
    // The attack procs: each item's strikes roll and land by the pipeline a neutral's passives go
    // through (`Strike`, `carried_strikes`).
    from(&ITEM_RECIPE_LESSER_CRIT),
    carried(
        &ITEM_LESSER_CRIT,
        Carried {
            damage: int(&ITEM_LESSER_CRIT, "bonus_damage"),
            strikes: &[CRYSTALYS_CRIT],
            ..NOTHING
        },
    ),
    from(&ITEM_RECIPE_GREATER_CRIT),
    carried(
        &ITEM_GREATER_CRIT,
        Carried {
            damage: int(&ITEM_GREATER_CRIT, "bonus_damage"),
            strikes: &[DAEDALUS_CRIT],
            ..NOTHING
        },
    ),
    from(&ITEM_RECIPE_REVENANTS_BROOCH),
    // Revenant's Brooch: a neutral artifact since 7.42 (`ItemPurchasable 0`), offered by neutral
    // crafting. Its Ghastly Strike is the same magical critical strike, at the artifact's
    // numbers; the shop item's damage and spell lifesteal are gone from the script.
    carried_neutral(
        &ITEM_REVENANTS_BROOCH,
        Carried {
            strikes: &[PHANTOM_CRIT],
            ..NOTHING
        },
    ),
    from(&ITEM_RECIPE_BASHER),
    // Skull Basher: its bash waits out the item's own cooldown (`bash_cooldown`, the item's
    // `AbilityCooldown`).
    ItemDef {
        carried: Carried {
            strikes: &[bash(&ITEM_BASHER, "bash_chance_melee")],
            ..BASHER
        },
        ranged: Some(Carried {
            strikes: &[bash(&ITEM_BASHER, "bash_chance_ranged")],
            ..BASHER
        }),
        ..from(&ITEM_BASHER)
    },
    from(&ITEM_RECIPE_BFURY),
    // Battle Fury: Quell against creeps, Cleave on a melee carrier's attacks, Chop Tree as a
    // Quelling Blade's.
    ItemDef {
        carried: Carried {
            damage_to_creeps: int(&ITEM_BFURY, "quelling_bonus"),
            strikes: &[BFURY_CLEAVE],
            ..BFURY
        },
        ranged: Some(Carried {
            damage_to_creeps: int(&ITEM_BFURY, "quelling_bonus_ranged"),
            ..BFURY
        }),
        aim: Some(Aim::Tree),
        effect: UseSpec::FellTree,
        ..from(&ITEM_BFURY)
    },
    carried(
        &ITEM_MAELSTROM,
        Carried {
            damage: int(&ITEM_MAELSTROM, "bonus_damage"),
            attack_speed: int(&ITEM_MAELSTROM, "bonus_attack_speed"),
            strikes: &[MAELSTROM_CHAIN],
            ..NOTHING
        },
    ),
    from(&ITEM_RECIPE_SPECIALISTS_ARRAY),
    // Specialist's Array: Splitshot on a ranged carrier's attacks alone ("Ranged Only").
    ItemDef {
        carried: SPECIALISTS_ARRAY,
        ranged: Some(Carried {
            strikes: &[SPLITSHOT],
            ..SPECIALISTS_ARRAY
        }),
        ..from(&ITEM_SPECIALISTS_ARRAY)
    },
    ItemDef {
        carried: Carried {
            damage_block: Some(block(&ITEM_VANGUARD, "block_damage_melee")),
            ..VANGUARD
        },
        ranged: Some(Carried {
            damage_block: Some(block(&ITEM_VANGUARD, "block_damage_ranged")),
            ..VANGUARD
        }),
        ..from(&ITEM_VANGUARD)
    },
    ItemDef {
        carried: Carried {
            hp_regen: regen(&ITEM_HEADDRESS, "health_regen"),
            ..NOTHING
        },
        modifiers: &[ItemModifier::buff(
            EffectId(101),
            Buff::of(
                Stat::HpRegen,
                [ITEM_HEADDRESS.first("aura_health_regen").hundredths() / 10; 4],
            ),
        )],
        auras: &[ItemAura {
            reaches: Reach::PlayerCombatants,
            ..ItemAura::allies(0, int(&ITEM_HEADDRESS, "aura_radius"))
        }],
        ..from(&ITEM_HEADDRESS)
    },
    from(&ITEM_RECIPE_HEADDRESS),
    ItemDef {
        carried: Carried {
            mana_regen: regen(&ITEM_RING_OF_BASILIUS, "mana_regen"),
            ..NOTHING
        },
        modifiers: &[ItemModifier::buff(
            EffectId(102),
            Buff::of(
                Stat::ManaRegen,
                [ITEM_RING_OF_BASILIUS.first("aura_mana_regen").hundredths(); 4],
            ),
        )],
        auras: &[ItemAura::allies(
            0,
            int(&ITEM_RING_OF_BASILIUS, "aura_radius"),
        )],
        ..from(&ITEM_RING_OF_BASILIUS)
    },
    from(&ITEM_RECIPE_RING_OF_BASILIUS),
    ItemDef {
        carried: Carried {
            armor: armor(&ITEM_BUCKLER, "armor"),
            ..NOTHING
        },
        modifiers: &[ItemModifier {
            superseded_by: &[ASSAULT_ARMOR_AURA, VLADMIR_AURA, RISTULS_AURA],
            ..ItemModifier::buff(
                EffectId(103),
                Buff::of(Stat::Armor, [int(&ITEM_BUCKLER, "bonus_aoe_armor"); 4]),
            )
        }],
        auras: &[ItemAura::allies(0, int(&ITEM_BUCKLER, "bonus_aoe_radius"))],
        ..from(&ITEM_BUCKLER)
    },
    from(&ITEM_RECIPE_BUCKLER),
    ItemDef {
        carried: Carried {
            armor: armor(&ITEM_MEKANSM, "bonus_armor"),
            ..NOTHING
        },
        modifiers: &[
            ItemModifier::buff(
                EffectId(104),
                Buff::of(
                    Stat::HpRegen,
                    [ITEM_MEKANSM.first("aura_health_regen").hundredths() / 10; 4],
                ),
            ),
            ItemModifier {
                lockout_family: Some(EffectId(105)),
                ..ItemModifier::buff(EffectId(105), Buff::many(&[]))
            },
        ],
        auras: &[ItemAura::allies(0, int(&ITEM_MEKANSM, "aura_radius"))],
        aim: Some(Aim::Own),
        immediate: true,
        effect: UseSpec::Support(AreaSupport {
            lockout: Some(1),
            lockout_margin: rules::TICKS_PER_SECOND,
            lockout_scope: crate::SupportLockout::Health,
            ..AreaSupport::recovery(
                int(&ITEM_MEKANSM, "heal_radius"),
                int(&ITEM_MEKANSM, "heal_amount"),
                0,
            )
        }),
        ..from(&ITEM_MEKANSM)
    },
    from(&ITEM_RECIPE_MEKANSM),
    ItemDef {
        carried: Carried {
            move_speed: int(&ITEM_ARCANE_BOOTS, "bonus_movement"),
            mana: int(&ITEM_ARCANE_BOOTS, "bonus_mana"),
            mana_regen: regen(&ITEM_ARCANE_BOOTS, "mana_regen"),
            ..NOTHING
        },
        modifiers: &[ItemModifier::buff(
            EffectId(102),
            Buff::of(
                Stat::ManaRegen,
                [ITEM_ARCANE_BOOTS.first("aura_mana_regen").hundredths(); 4],
            ),
        )],
        auras: &[ItemAura::allies(0, int(&ITEM_ARCANE_BOOTS, "aura_radius"))],
        aim: Some(Aim::Own),
        immediate: true,
        effect: UseSpec::Support(AreaSupport::recovery(
            int(&ITEM_ARCANE_BOOTS, "replenish_radius"),
            0,
            int(&ITEM_ARCANE_BOOTS, "replenish_amount"),
        )),
        ..from(&ITEM_ARCANE_BOOTS)
    },
    from(&ITEM_RECIPE_ARCANE_BOOTS),
    ItemDef {
        carried: Carried {
            attributes: Attributes {
                strength: Fixed::from_int(int(&ITEM_ANCIENT_JANGGO, "bonus_str")),
                intelligence: Fixed::from_int(int(&ITEM_ANCIENT_JANGGO, "bonus_int")),
                agility: Fixed::ZERO,
            },
            ..NOTHING
        },
        modifiers: &[
            ItemModifier {
                buff_family: Some(EffectId(106)),
                ..ItemModifier::buff(
                    EffectId(106),
                    Buff::two(
                        Stat::MoveFlat,
                        [int(&ITEM_ANCIENT_JANGGO, "aura_movement_speed"); 4],
                        Stat::HpRegen,
                        [ITEM_ANCIENT_JANGGO.first("aura_health_regen").hundredths() / 10; 4],
                    ),
                )
            },
            ItemModifier {
                ticks: ticks(&ITEM_ANCIENT_JANGGO, "duration"),
                priority: 0, // Base Endurance family rank.
                buff_family: Some(EffectId(107)),
                ..ItemModifier::buff(
                    EffectId(107),
                    Buff::two(
                        Stat::AttackSpeed,
                        [int(&ITEM_ANCIENT_JANGGO, "bonus_attack_speed_pct"); 4],
                        Stat::MovePct,
                        [int(&ITEM_ANCIENT_JANGGO, "bonus_movement_speed_pct"); 4],
                    ),
                )
            },
        ],
        auras: &[ItemAura::allies(0, int(&ITEM_ANCIENT_JANGGO, "radius"))],
        aim: Some(Aim::Own),
        immediate: true,
        ignores_channel: true,
        effect: UseSpec::Support(AreaSupport {
            grants: &[1],
            ..AreaSupport::recovery(int(&ITEM_ANCIENT_JANGGO, "radius"), 0, 0)
        }),
        ..from(&ITEM_ANCIENT_JANGGO)
    },
    from(&ITEM_RECIPE_ANCIENT_JANGGO),
    ItemDef {
        carried: Carried {
            hp_regen: regen(&ITEM_PIPE, "health_regen"),
            magic_resist_bp: magic_resist(&ITEM_PIPE, "magic_resistance"),
            ..NOTHING
        },
        modifiers: &[
            ItemModifier::buff(
                EffectId(108),
                Buff::two(
                    Stat::MagicResistPct,
                    [int(&ITEM_PIPE, "magic_resistance_aura"); 4],
                    Stat::MagicResistCreepPct,
                    [int(&ITEM_PIPE, "magic_resistance_aura"); 4],
                ),
            ),
            ItemModifier {
                ticks: ticks(&ITEM_PIPE, "barrier_duration"),
                basic_dispel: matches!(ITEM_PIPE.dispel, crate::item_data::Dispel::Basic),
                barrier: Some(ItemBarrier {
                    kind: DamageKind::Magical,
                    amount: int(&ITEM_PIPE, "barrier_block"),
                }),
                ..ItemModifier::buff(EffectId(109), Buff::many(&[]))
            },
            ItemModifier {
                lockout_family: Some(EffectId(110)),
                ..ItemModifier::buff(EffectId(110), Buff::many(&[]))
            },
        ],
        auras: &[ItemAura::allies(0, int(&ITEM_PIPE, "aura_radius"))],
        aim: Some(Aim::Own),
        immediate: true,
        effect: UseSpec::Support(AreaSupport {
            grants: &[1],
            lockout: if int(&ITEM_PIPE, "add_nostack_debuff") != 0 {
                Some(2)
            } else {
                None
            },
            lockout_margin: rules::TICKS_PER_SECOND,
            reaches: Reach::CombatantsAndBuildings,
            ..AreaSupport::recovery(int(&ITEM_PIPE, "barrier_radius"), 0, 0)
        }),
        ..from(&ITEM_PIPE)
    },
    from(&ITEM_RECIPE_PIPE),
    ItemDef {
        carried: Carried {
            mana: int(&ITEM_GUARDIAN_GREAVES, "bonus_mana"),
            move_speed: int(&ITEM_GUARDIAN_GREAVES, "bonus_movement"),
            armor: armor(&ITEM_GUARDIAN_GREAVES, "bonus_armor"),
            mana_regen: regen(&ITEM_GUARDIAN_GREAVES, "mana_regen"),
            ..NOTHING
        },
        modifiers: &[
            ItemModifier::buff(
                EffectId(111),
                Buff::two(
                    Stat::HpRegen,
                    [ITEM_GUARDIAN_GREAVES
                        .first("aura_health_regen")
                        .hundredths()
                        / 10; 4],
                    Stat::ManaRegen,
                    [ITEM_GUARDIAN_GREAVES.first("aura_mana_regen").hundredths(); 4],
                ),
            ),
            // 7.41f's low-health bonus (`aura_health_regen_bonus` 14.5 below
            // `aura_bonus_threshold` 25%), which 7.42 took out with its values: kept, laid by no
            // aura, to be offered again.
            ItemModifier {
                ticks: 1,
                ..ItemModifier::buff(
                    EffectId(112),
                    Buff::of(
                        Stat::HpRegen,
                        [(GREAVES_741_LOW_HEALTH_REGEN_HUNDREDTHS
                            - ITEM_GUARDIAN_GREAVES
                                .first("aura_health_regen")
                                .hundredths())
                            / 10; 4],
                    ),
                )
            },
            ItemModifier {
                lockout_family: Some(EffectId(105)),
                ..ItemModifier::buff(EffectId(105), Buff::many(&[]))
            },
        ],
        // 7.42: "Guardian Aura no longer provides 14.5 bonus health regeneration to the wearer
        // when below 25% health" (its effect id 112 stays reserved).
        auras: &[ItemAura::allies(
            0,
            int(&ITEM_GUARDIAN_GREAVES, "aura_radius"),
        )],
        aim: Some(Aim::Own),
        immediate: true,
        effect: UseSpec::Support(AreaSupport {
            lockout: Some(2),
            lockout_margin: rules::TICKS_PER_SECOND,
            lockout_scope: crate::SupportLockout::Health,
            dispel_self: true,
            ..AreaSupport::recovery(
                int(&ITEM_GUARDIAN_GREAVES, "replenish_radius"),
                int(&ITEM_GUARDIAN_GREAVES, "replenish_health"),
                int(&ITEM_GUARDIAN_GREAVES, "replenish_mana"),
            )
        }),
        ..from(&ITEM_GUARDIAN_GREAVES)
    },
    from(&ITEM_RECIPE_GUARDIAN_GREAVES),
    ItemDef {
        carried: Carried {
            armor: armor(&ITEM_ASSAULT, "bonus_armor"),
            attack_speed: int(&ITEM_ASSAULT, "bonus_attack_speed"),
            ..NOTHING
        },
        modifiers: &[
            ItemModifier::buff(
                ASSAULT_ARMOR_AURA,
                Buff::two(
                    Stat::Armor,
                    [int(&ITEM_ASSAULT, "aura_positive_armor"); 4],
                    Stat::AttackSpeed,
                    [int(&ITEM_ASSAULT, "aura_attack_speed"); 4],
                ),
            ),
            ItemModifier {
                pierces_immunity: true,
                ..ItemModifier::buff(
                    EffectId(114),
                    Buff::of(Stat::Armor, [int(&ITEM_ASSAULT, "aura_negative_armor"); 4]),
                )
            },
        ],
        auras: &[
            ItemAura {
                reaches: Reach::CombatantsAndBuildings,
                ..ItemAura::allies(0, int(&ITEM_ASSAULT, "aura_radius"))
            },
            ItemAura {
                reaches: Reach::CombatantsAndBuildings,
                ..ItemAura::enemies(1, int(&ITEM_ASSAULT, "aura_radius"))
            },
        ],
        ..from(&ITEM_ASSAULT)
    },
    from(&ITEM_RECIPE_ASSAULT),
    ItemDef {
        carried: Carried {
            armor: armor(&ITEM_VLADMIR, "armor"),
            mana_regen: regen(&ITEM_VLADMIR, "mana_regen"),
            ..NOTHING
        },
        modifiers: &[ItemModifier::buff(
            VLADMIR_AURA,
            Buff::many(&[
                (Stat::Armor, [int(&ITEM_VLADMIR, "armor_aura"); 4]),
                (
                    Stat::ManaRegen,
                    [ITEM_VLADMIR.first("mana_regen_aura").hundredths(); 4],
                ),
                (
                    Stat::LifestealPct,
                    [int(&ITEM_VLADMIR, "lifesteal_aura"); 4],
                ),
                (Stat::DamagePct, [int(&ITEM_VLADMIR, "damage_aura"); 4]),
            ]),
        )],
        auras: &[ItemAura::allies(0, int(&ITEM_VLADMIR, "aura_radius"))],
        ..from(&ITEM_VLADMIR)
    },
    ItemDef {
        carried: Carried {
            damage: int(&ITEM_RADIANCE, "bonus_damage"),
            evasion: odds(&ITEM_RADIANCE, "evasion"),
            ..NOTHING
        },
        modifiers: &[ItemModifier {
            pulse: Some(DamagePulse {
                damage: int(&ITEM_RADIANCE, "aura_damage"),
                illusion_damage: int(&ITEM_RADIANCE, "aura_damage_illusions"),
                kind: DamageKind::Magical,
                period: rules::TICKS_PER_SECOND,
            }),
            ..ItemModifier::buff(EffectId(116), Buff::many(&[]))
        }],
        auras: &[ItemAura::enemies(0, int(&ITEM_RADIANCE, "aura_radius"))],
        aim: Some(Aim::Own),
        immediate: true,
        ignores_channel: true,
        effect: UseSpec::Toggle,
        ..from(&ITEM_RADIANCE)
    },
    ItemDef {
        carried: Carried {
            armor: armor(&ITEM_SHIVAS_GUARD, "bonus_armor"),
            aoe_bonus: int(&ITEM_SHIVAS_GUARD, "bonus_aoe"),
            ..NOTHING
        },
        modifiers: &[
            // 7.41: Freezing Aura pierces debuff immunity, with no restoration reduction.
            ItemModifier {
                pierces_immunity: true,
                ..ItemModifier::buff(
                    EffectId(117),
                    Buff::of(
                        Stat::AttackSpeed,
                        [int(&ITEM_SHIVAS_GUARD, "aura_attack_speed"); 4],
                    ),
                )
            },
            ItemModifier {
                ticks: ticks(&ITEM_SHIVAS_GUARD, "blast_debuff_duration"),
                ..ItemModifier::buff(
                    EffectId(118),
                    Buff::of(
                        Stat::MovePct,
                        [int(&ITEM_SHIVAS_GUARD, "blast_movement_speed"); 4],
                    ),
                )
            },
        ],
        auras: &[ItemAura::enemies(0, int(&ITEM_SHIVAS_GUARD, "aura_radius"))],
        aim: Some(Aim::Own),
        immediate: true,
        ignores_channel: true,
        effect: UseSpec::Wave(AreaWaveSpec {
            pierces_immunity: pierces_immunity(&ITEM_SHIVAS_GUARD),
            radius: int(&ITEM_SHIVAS_GUARD, "blast_radius"),
            speed: int(&ITEM_SHIVAS_GUARD, "blast_speed"),
            damage: int(&ITEM_SHIVAS_GUARD, "blast_damage"),
            debuff: 1,
        }),
        ..from(&ITEM_SHIVAS_GUARD)
    },
    from(&ITEM_RECIPE_SHIVAS_GUARD),
    ItemDef {
        carried: Carried {
            move_speed: int(&ITEM_TRANQUIL_BOOTS, "bonus_movement_speed"),
            hp_regen: regen(&ITEM_TRANQUIL_BOOTS, "bonus_health_regen"),
            ..NOTHING
        },
        attack_break: Some(crate::AttackBreak {
            ticks: ticks(&ITEM_TRANQUIL_BOOTS, "break_time"),
            // 7.42's Respite "now provides 2 Health Regen while on cooldown instead of 0".
            broken: Carried {
                move_speed: int(&ITEM_TRANQUIL_BOOTS, "broken_movement_speed"),
                hp_regen: regen(&ITEM_TRANQUIL_BOOTS, "broken_health_regen"),
                ..NOTHING
            },
        }),
        ..from(&ITEM_TRANQUIL_BOOTS)
    },
    ItemDef {
        carried: Carried {
            attributes: Attributes {
                strength: Fixed::from_int(int(&ITEM_BOOTS_OF_BEARING, "bonus_str")),
                agility: Fixed::ZERO,
                intelligence: Fixed::from_int(int(&ITEM_BOOTS_OF_BEARING, "bonus_int")),
            },
            move_speed: int(&ITEM_BOOTS_OF_BEARING, "bonus_movement_speed"),
            hp_regen: regen(&ITEM_BOOTS_OF_BEARING, "bonus_health_regen"),
            ..NOTHING
        },
        modifiers: &[
            ItemModifier {
                priority: 1, // Upgraded Swiftness family rank.
                buff_family: Some(EffectId(106)),
                ..ItemModifier::buff(
                    EffectId(119),
                    Buff::two(
                        Stat::MoveFlat,
                        [int(&ITEM_BOOTS_OF_BEARING, "aura_movement_speed"); 4],
                        Stat::HpRegen,
                        [ITEM_BOOTS_OF_BEARING
                            .first("aura_health_regen")
                            .hundredths()
                            / 10; 4],
                    ),
                )
            },
            ItemModifier {
                ticks: ticks(&ITEM_BOOTS_OF_BEARING, "duration"),
                priority: 1, // Upgraded Endurance family rank.
                buff_family: Some(EffectId(107)),
                ..ItemModifier::buff(
                    EffectId(120),
                    Buff::two(
                        Stat::AttackSpeed,
                        [int(&ITEM_BOOTS_OF_BEARING, "bonus_attack_speed_pct"); 4],
                        Stat::MovePct,
                        [int(&ITEM_BOOTS_OF_BEARING, "bonus_movement_speed_pct"); 4],
                    ),
                )
            },
            ItemModifier {
                ticks: ticks(&ITEM_BOOTS_OF_BEARING, "bonus_ms_duration"),
                ..ItemModifier::buff(EffectId(121), Buff::of(Stat::SlowResistPct, [100; 4]))
            },
        ],
        auras: &[ItemAura::allies(0, int(&ITEM_BOOTS_OF_BEARING, "radius"))],
        aim: Some(Aim::Own),
        immediate: true,
        ignores_channel: true,
        effect: UseSpec::Support(AreaSupport {
            grants: &[1, 2],
            ..AreaSupport::recovery(int(&ITEM_BOOTS_OF_BEARING, "radius"), 0, 0)
        }),
        ..from(&ITEM_BOOTS_OF_BEARING)
    },
    ItemDef {
        aim: Some(Aim::Own),
        carried: Carried {
            attributes: Attributes::all(int(&ITEM_CRELLAS_CROZIER, "bonus_all_stats")),
            hp: int(&ITEM_CRELLAS_CROZIER, "bonus_health"),
            mana: int(&ITEM_CRELLAS_CROZIER, "bonus_mana"),
            ..NOTHING
        },
        modifiers: &[
            ItemModifier {
                restoration: Some(RestorationAura {
                    passive_cut_pct: int(&ITEM_CRELLAS_CROZIER, "health_steal"),
                    active_redirect_pct: int(&ITEM_CRELLAS_CROZIER, "active_health_steal"),
                    active: 1,
                }),
                ..ItemModifier::buff(EffectId(123), Buff::many(&[]))
            },
            ItemModifier {
                ticks: ticks(&ITEM_CRELLAS_CROZIER, "duration"),
                collection_period: Some(ticks(&ITEM_CRELLAS_CROZIER, "interval")),
                movement_steal: Some(MovementSteal {
                    period: ticks(&ITEM_CRELLAS_CROZIER, "interval"),
                    radius: int(&ITEM_CRELLAS_CROZIER, "active_radius"),
                    debuff: 3,
                    buff: 4,
                }),
                ..ItemModifier::buff(EffectId(124), Buff::many(&[]))
            },
            ItemModifier {
                ticks: ticks(&ITEM_CRELLAS_CROZIER, "duration"),
                ethereal_pct: Some(-int(&ITEM_CRELLAS_CROZIER, "extra_spell_damage_percent")),
                ..ItemModifier::buff(bota_proto::EffectId::GHOST_FORM, Buff::many(&[]))
            },
            ItemModifier {
                ticks: ticks(&ITEM_CRELLAS_CROZIER, "stack_duration"),
                stacking: true,
                ..ItemModifier::buff(
                    EffectId(125),
                    Buff::of(
                        Stat::MovePct,
                        [-int(&ITEM_CRELLAS_CROZIER, "movespeed_steal_pct"); 4],
                    ),
                )
            },
            ItemModifier {
                ticks: ticks(&ITEM_CRELLAS_CROZIER, "stack_duration"),
                stacking: true,
                ..ItemModifier::buff(
                    EffectId(126),
                    Buff::of(
                        Stat::MovePct,
                        [int(&ITEM_CRELLAS_CROZIER, "movespeed_steal_pct"); 4],
                    ),
                )
            },
        ],
        auras: &[ItemAura {
            reaches: Reach::Heroes,
            ..ItemAura::enemies(0, int(&ITEM_CRELLAS_CROZIER, "radius"))
        }],
        effect: UseSpec::Support(AreaSupport {
            grants: &[1, 2],
            reaches: Reach::Bearer,
            ..AreaSupport::recovery(0, 0, 0)
        }),
        ..from(&ITEM_CRELLAS_CROZIER)
    },
    from(&ITEM_RECIPE_CRELLAS_CROZIER),
    // 7.42: Maelstrom "now requires a recipe (900) instead of a Javelin (900)".
    from(&ITEM_RECIPE_MAELSTROM),
    ItemDef {
        permanent: Some(crate::PermanentItem {
            upgrade: crate::HeroUpgrade::Shard,
            on: crate::UpgradeOn::Purchase,
        }),
        limits: ITEM_AGHANIMS_SHARD.limits,
        ..from(&ITEM_AGHANIMS_SHARD)
    },
    ItemDef {
        permanent: Some(crate::PermanentItem {
            upgrade: crate::HeroUpgrade::Shard,
            on: crate::UpgradeOn::Use,
        }),
        aim: Some(Aim::Own),
        immediate: true,
        spends: Spends::All,
        limits: ITEM_AGHANIMS_SHARD_ROSHAN.limits,
        ..from(&ITEM_AGHANIMS_SHARD_ROSHAN)
    },
    from(&ITEM_RECIPE_ULTIMATE_SCEPTER),
    ItemDef {
        carried: Carried {
            attributes: Attributes::all(int(&ITEM_ULTIMATE_SCEPTER, "bonus_all_stats")),
            hp: int(&ITEM_ULTIMATE_SCEPTER, "bonus_health"),
            mana: int(&ITEM_ULTIMATE_SCEPTER, "bonus_mana"),
            ..NOTHING
        },
        limits: ITEM_ULTIMATE_SCEPTER.limits,
        ..from(&ITEM_ULTIMATE_SCEPTER)
    },
    ItemDef {
        permanent: Some(crate::PermanentItem {
            upgrade: crate::HeroUpgrade::Scepter,
            on: crate::UpgradeOn::RecipePart,
        }),
        ..from(&ITEM_RECIPE_ULTIMATE_SCEPTER_2)
    },
    ItemDef {
        permanent: Some(crate::PermanentItem {
            upgrade: crate::HeroUpgrade::Scepter,
            on: crate::UpgradeOn::Assemble,
        }),
        limits: ITEM_ULTIMATE_SCEPTER_2.limits,
        ..from(&ITEM_ULTIMATE_SCEPTER_2)
    },
    ItemDef {
        permanent: Some(crate::PermanentItem {
            upgrade: crate::HeroUpgrade::Scepter,
            on: crate::UpgradeOn::Use,
        }),
        aim: Some(Aim::Own),
        immediate: true,
        spends: Spends::All,
        limits: ITEM_ULTIMATE_SCEPTER_ROSHAN.limits,
        ..from(&ITEM_ULTIMATE_SCEPTER_ROSHAN)
    },
    // Dota 7.42 neutral artifacts and enchantments (ids 164..=229; Revenant's Brooch is #121).
    // Plain stat bonuses flow through Carried; actives and scripted passives are deferred.
    // Tier 1 artifacts.
    ItemDef {
        // `hp_regen` is 0 in the script.
        carried: Carried {
            attack_return_hero: int(&ITEM_CHIPPED_VEST, "damage_return_hero"),
            attack_return_creep: int(&ITEM_CHIPPED_VEST, "damage_return_creep"),
            ..NOTHING
        },
        ..neutral_from(&ITEM_CHIPPED_VEST)
    },
    ItemDef {
        // Pipe's barrier, physical, on the units a player controls; the slow is the user's alone.
        modifiers: &[
            ItemModifier {
                ticks: ticks(&ITEM_ASH_LEGION_SHIELD, "duration"),
                barrier: Some(ItemBarrier {
                    kind: DamageKind::Physical,
                    amount: int(&ITEM_ASH_LEGION_SHIELD, "block_amount"),
                }),
                ..ItemModifier::buff(EffectId(135), Buff::many(&[]))
            },
            ItemModifier {
                ticks: ticks(&ITEM_ASH_LEGION_SHIELD, "duration"),
                ..ItemModifier::buff(
                    EffectId(136),
                    Buff::of(Stat::MovePct, [-int(&ITEM_ASH_LEGION_SHIELD, "slow"); 4]),
                )
            },
        ],
        aim: Some(Aim::Own),
        immediate: true,
        effect: UseSpec::Support(AreaSupport {
            grants: &[0],
            self_grants: &[1],
            reaches: Reach::PlayerCombatants,
            ..AreaSupport::recovery(int(&ITEM_ASH_LEGION_SHIELD, "block_radius"), 0, 0)
        }),
        ..neutral_from(&ITEM_ASH_LEGION_SHIELD)
    },
    carried_neutral(
        &ITEM_POSSESSED_MASK,
        Carried {
            attack_heal: int(&ITEM_POSSESSED_MASK, "lifesteal"),
            ..NOTHING
        },
    ),
    neutral_from(&ITEM_DORMANT_CURIO),
    ItemDef {
        aim: Some(Aim::Own),
        immediate: true,
        effect: UseSpec::NeutralActive,
        ..neutral_from(&ITEM_RED_LEDGER)
    },
    carried_neutral(
        &ITEM_WEIGHTED_DICE,
        Carried {
            roll_count: int(&ITEM_WEIGHTED_DICE, "roll_count"),
            max_damage: int(&ITEM_WEIGHTED_DICE, "bonus_max_damage"),
            ..NOTHING
        },
    ),
    ItemDef {
        aim: Some(Aim::Unit),
        // Ribbit raises regeneration for its whole duration: a mend of that many points over it,
        // which damage does not put out. Its extra speed in water has no place in `Mend`.
        effect: UseSpec::Mend(Mend {
            breaks: false,
            ..mend(
                &ITEM_POLLIWOG_CHARM,
                Pool::Health,
                "regen_boost",
                "duration",
                false,
            )
        }),
        ..neutral_from(&ITEM_POLLIWOG_CHARM)
    },
    ItemDef {
        aim: Some(Aim::Point),
        effect: UseSpec::NeutralActive,
        ..neutral_from(&ITEM_SEEDS_OF_SERENITY)
    },
    ItemDef {
        aim: Some(Aim::Own),
        effect: UseSpec::NeutralActive,
        ..neutral_from(&ITEM_FORAGERS_KIT)
    },
    ItemDef {
        // Janggo's grant: a timed buff laid on every allied unit about the user, the user too.
        modifiers: &[ItemModifier {
            ticks: ticks(&ITEM_KOBOLD_CUP, "buff_duration"),
            ..ItemModifier::buff(
                EffectId(134),
                Buff::of(Stat::MovePct, [int(&ITEM_KOBOLD_CUP, "movespeed_pct"); 4]),
            )
        }],
        aim: Some(Aim::Own),
        immediate: true,
        effect: UseSpec::Support(AreaSupport {
            grants: &[0],
            ..AreaSupport::recovery(int(&ITEM_KOBOLD_CUP, "buff_radius"), 0, 0)
        }),
        ..neutral_from(&ITEM_KOBOLD_CUP)
    },
    ItemDef {
        // Feathers (inactive): +15 flat MS; Stones (active): +5 armor, +30% knockback resist.
        aim: Some(Aim::Own),
        immediate: true,
        effect: UseSpec::Toggle,
        ..neutral_from(&ITEM_STONEFEATHER_SATCHEL)
    },
    // Tumbler's Toy (`item_pogo_stick`): "gets disabled for 3 seconds if its owner receives
    // damage from a player source" [LOC DOTA_Tooltip_Ability_item_pogo_stick_Description]; the
    // script names no key for the three seconds.
    ItemDef {
        aim: Some(Aim::Own),
        effect: UseSpec::NeutralActive,
        breaks_on_damage: 3 * rules::TICKS_PER_SECOND,
        ..neutral_from(&ITEM_POGO_STICK)
    },
    // Tier 1-4 multi-level enchantments.
    ItemDef {
        carried_levels: &[quickened_level(0), quickened_level(1), quickened_level(2)],
        ..neutral_from(&ITEM_ENHANCEMENT_QUICKENED)
    },
    ItemDef {
        carried_levels: &[vital_level(0), vital_level(1)],
        ..neutral_from(&ITEM_ENHANCEMENT_VITAL)
    },
    ItemDef {
        carried_levels: &[brawny_level(0), brawny_level(1), brawny_level(2)],
        ..neutral_from(&ITEM_ENHANCEMENT_BRAWNY)
    },
    ItemDef {
        carried_levels: &[tough_level(0), tough_level(1), tough_level(2)],
        ..neutral_from(&ITEM_ENHANCEMENT_TOUGH)
    },
    ItemDef {
        carried_levels: &[alert_level(0), alert_level(1), alert_level(2)],
        ..neutral_from(&ITEM_ENHANCEMENT_ALERT)
    },
    ItemDef {
        carried_levels: &[mystical_level(0), mystical_level(1), mystical_level(2)],
        ..neutral_from(&ITEM_ENHANCEMENT_MYSTICAL)
    },
    // Tier 2 artifacts.
    ItemDef {
        aim: Some(Aim::Unit),
        effect: UseSpec::NeutralActive,
        ..neutral_from(&ITEM_PSYCHIC_HEADBAND)
    },
    neutral_from(&ITEM_SAFETY_BUBBLE),
    ItemDef {
        modifiers: &[ItemModifier {
            ticks: ticks(&ITEM_METAMORPHIC_MANDIBLE, "duration"),
            potent_ticks: int(&ITEM_METAMORPHIC_MANDIBLE, "apply_curio_bonus_duration") != 0,
            basic_dispel: true,
            ..ItemModifier::buff(
                EffectId(126),
                Buff::many(&[
                    (
                        Stat::MagicResistPct,
                        [int(&ITEM_METAMORPHIC_MANDIBLE, "bonus_magic_resistance"); 4],
                    ),
                    (
                        Stat::MovePct,
                        [int(&ITEM_METAMORPHIC_MANDIBLE, "bonus_movespeed"); 4],
                    ),
                    (
                        Stat::BaseArmorPct,
                        [-int(&ITEM_METAMORPHIC_MANDIBLE, "armor_decrease"); 4],
                    ),
                ]),
            )
        }],
        aim: Some(Aim::Own),
        effect: UseSpec::Support(AreaSupport {
            grants: &[0],
            reaches: Reach::Bearer,
            ..AreaSupport::recovery(0, 0, 0)
        }),
        ..neutral_from(&ITEM_METAMORPHIC_MANDIBLE)
    },
    ItemDef {
        modifiers: &[ItemModifier {
            ticks: ticks(&ITEM_JIDI_POLLEN_BAG, "debuff_duration"),
            basic_dispel: true,
            ..ItemModifier::buff(
                EffectId(190),
                Buff::of(
                    Stat::RestorationCutPct,
                    [int(&ITEM_JIDI_POLLEN_BAG, "health_regen_loss"); 4],
                ),
            )
        }],
        aim: Some(Aim::Own),
        immediate: true,
        effect: UseSpec::NeutralActive,
        ..neutral_from(&ITEM_JIDI_POLLEN_BAG)
    },
    ItemDef {
        aim: Some(Aim::Unit),
        effect: UseSpec::NeutralActive,
        ..neutral_from(&ITEM_BRICK)
    },
    ItemDef {
        modifiers: &[ItemModifier {
            ticks: ticks(&ITEM_CRIPPLING_CROSSBOW, "duration"),
            basic_dispel: true,
            ..ItemModifier::buff(
                EffectId(125),
                Buff::many(&[
                    (
                        Stat::MovePct,
                        [-int(&ITEM_CRIPPLING_CROSSBOW, "slow_pct"); 4],
                    ),
                    (
                        Stat::RestorationCutPct,
                        [int(&ITEM_CRIPPLING_CROSSBOW, "heal_reduce"); 4],
                    ),
                ]),
            )
        }],
        aim: Some(Aim::Unit),
        effect: UseSpec::TargetEffect(TargetEffectSpec {
            team: ItemTargetTeam::Enemy,
            pierces_immunity: false,
            projectile_speed: Some(int(&ITEM_CRIPPLING_CROSSBOW, "projectile_speed")),
            disjointable: true,
            enemy_grants: &[0],
            ally_grants: &[],
            self_grants: &[],
            enemy_damage: Some(EffectDamage {
                base: int(&ITEM_CRIPPLING_CROSSBOW, "damage"),
                kind: DamageKind::Magical,
                caster_attributes_pct: 0,
            }),
        }),
        ..neutral_from(&ITEM_CRIPPLING_CROSSBOW)
    },
    carried_neutral(
        &ITEM_IMP_CLAW,
        Carried {
            strikes: &[IMP_CLAW_CRIT],
            ..NOTHING
        },
    ),
    neutral_from(&ITEM_GUNPOWDER_GAUNTLETS),
    neutral_from(&ITEM_DEFIANT_SHELL),
    // Partisan's Brand raises only spell damage on player-controlled targets, which the
    // server's hit amplification applies; it carries no stat of its own.
    neutral_from(&ITEM_PARTISANS_BRAND),
    neutral_from(&ITEM_SPELLSLINGER),
    ItemDef {
        aim: Some(Aim::Own),
        ally_target: true,
        immediate: true,
        effect: UseSpec::NeutralActive,
        ..neutral_from(&ITEM_MANA_DRAUGHT)
    },
    // Tier 2-3 enchantments.
    ItemDef {
        carried_levels: &[crude_level(0), crude_level(1)],
        ..neutral_from(&ITEM_ENHANCEMENT_CRUDE)
    },
    ItemDef {
        carried_levels: &[nimble_level(0), nimble_level(1)],
        ..neutral_from(&ITEM_ENHANCEMENT_NIMBLE)
    },
    ItemDef {
        carried_levels: &[keen_eyed_level(0), keen_eyed_level(1)],
        ..neutral_from(&ITEM_ENHANCEMENT_KEEN_EYED)
    },
    ItemDef {
        carried_levels: &[titanic_level(0), titanic_level(1)],
        ..neutral_from(&ITEM_ENHANCEMENT_TITANIC)
    },
    // Tier 3 artifacts (Revenant's Brooch is id 121 above).
    neutral_from(&ITEM_PROPHETS_PENDULUM),
    ItemDef {
        magic_block: Some(MagicBlock {
            amount: int(&ITEM_DANDELION_AMULET, "magic_block"),
            min_damage: int(&ITEM_DANDELION_AMULET, "min_damage"),
        }),
        ..neutral_from(&ITEM_DANDELION_AMULET)
    },
    ItemDef {
        modifiers: &[ItemModifier {
            ticks: ticks(&ITEM_IDOL_OF_SCREEAUK, "duration"),
            potent_ticks: int(&ITEM_IDOL_OF_SCREEAUK, "apply_curio_bonus_duration") != 0,
            basic_dispel: true,
            ..ItemModifier::buff(
                EffectId(182),
                Buff::many(&[
                    (
                        Stat::SlowResistPct,
                        [int(&ITEM_IDOL_OF_SCREEAUK, "slow_resist"); 4],
                    ),
                    (
                        Stat::EvasionPct,
                        [int(&ITEM_IDOL_OF_SCREEAUK, "evasion"); 4],
                    ),
                ]),
            )
        }],
        aim: Some(Aim::Own),
        effect: UseSpec::Support(AreaSupport {
            grants: &[0],
            reaches: Reach::Bearer,
            ..AreaSupport::recovery(0, 0, 0)
        }),
        ..neutral_from(&ITEM_IDOL_OF_SCREEAUK)
    },
    neutral_from(&ITEM_BALMHOOK),
    neutral_from(&ITEM_RATTLECAGE),
    neutral_from(&ITEM_STORMCRAFTER),
    neutral_from(&ITEM_ENCHANTERS_BAUBLE),
    ItemDef {
        auras: &[ItemAura::enemies(
            0,
            int(&ITEM_CEREMONIAL_ROBE, "aura_radius"),
        )],
        modifiers: &[ItemModifier::buff(
            EffectId(123),
            Buff::many(&[
                (
                    Stat::StatusResistPct,
                    [-int(&ITEM_CEREMONIAL_ROBE, "status_resistance"); 4],
                ),
                (
                    Stat::MagicResistPct,
                    [-int(&ITEM_CEREMONIAL_ROBE, "magic_resistance"); 4],
                ),
            ]),
        )],
        ..neutral_from(&ITEM_CEREMONIAL_ROBE)
    },
    carried_neutral(
        &ITEM_HARMONIZER,
        Carried {
            mana_cost_cut_bp: bp(&ITEM_HARMONIZER, "manacost_reduction"),
            spell_lifesteal_pct: int(&ITEM_HARMONIZER, "spell_lifesteal"),
            ..NOTHING
        },
    ),
    ItemDef {
        modifiers: &[ItemModifier {
            ticks: ticks(&ITEM_VILE_PHIAL, "poison_duration"),
            basic_dispel: true,
            ..ItemModifier::buff(
                EffectId(178),
                Buff::of(
                    Stat::RestorationCutPct,
                    [int(&ITEM_VILE_PHIAL, "heal_reduce"); 4],
                ),
            )
        }],
        ..neutral_from(&ITEM_VILE_PHIAL)
    },
    neutral_from(&ITEM_SERRATED_SHIV),
    // Tier 3 enchantment.
    carried_neutral(
        &ITEM_ENHANCEMENT_GREEDY,
        Carried {
            bonus_gpm: int(&ITEM_ENHANCEMENT_GREEDY, "bonus_gpm"),
            mana: int(&ITEM_ENHANCEMENT_GREEDY, "bonus_mana"),
            damage: int(&ITEM_ENHANCEMENT_GREEDY, "bonus_damage"),
            ..NOTHING
        },
    ),
    // Tier 4 artifacts.
    ItemDef {
        aim: Some(Aim::Point),
        breaks_on_damage: ticks(&ITEM_FALLEN_SKY, "blink_damage_cooldown"),
        effect: UseSpec::NeutralActive,
        ..neutral_from(&ITEM_FALLEN_SKY)
    },
    ItemDef {
        aim: Some(Aim::Own),
        immediate: true,
        effect: UseSpec::NeutralActive,
        ..neutral_from(&ITEM_FLICKER)
    },
    ItemDef {
        modifiers: &[ItemModifier {
            ticks: ticks(&ITEM_MINOTAUR_HORN, "duration"),
            potent_ticks: int(&ITEM_MINOTAUR_HORN, "apply_curio_bonus_duration") != 0,
            debuff_immune: true,
            ..ItemModifier::buff(
                crate::ITEM_DEBUFF_IMMUNITY_EFFECT,
                Buff::of(
                    Stat::MagicResistPct,
                    [int(&ITEM_MINOTAUR_HORN, "magic_resist"); 4],
                ),
            )
        }],
        aim: Some(Aim::Own),
        immediate: true,
        effect: UseSpec::Support(AreaSupport {
            grants: &[0],
            dispel_self: true,
            reaches: Reach::Bearer,
            ..AreaSupport::recovery(0, 0, 0)
        }),
        ..neutral_from(&ITEM_MINOTAUR_HORN)
    },
    neutral_from(&ITEM_MIND_BREAKER),
    carried_neutral(
        &ITEM_DIVINE_REGALIA,
        Carried {
            outgoing_damage_pct: int(&ITEM_DIVINE_REGALIA, "outgoing_damage"),
            ..NOTHING
        },
    ),
    ItemDef {
        aim: Some(Aim::Point),
        effect: UseSpec::NeutralActive,
        ..neutral_from(&ITEM_HEAVY_BLADE)
    },
    // Helm of the Hivemind: its wearer gains `cast_range`, and `bonus_cast_range` more and
    // `hp_loss_pct` less maximum health for every assimilated hero (every hero wearing one, on
    // both teams, itself included) [LOC `DOTA_Tooltip_Ability_item_helm_of_the_hivemind_Description`].
    // The server lays both on each wearer: the first worth the assimilated count times the
    // wearer's Artifact Potency in percent, the second stacked once per assimilated hero.
    ItemDef {
        carried: Carried {
            cast_range_bonus: int(&ITEM_HELM_OF_THE_HIVEMIND, "cast_range"),
            ..NOTHING
        },
        modifiers: &[
            ItemModifier::buff(
                EffectId(124),
                Buff::of(
                    Stat::CastRangeBonus,
                    [int(&ITEM_HELM_OF_THE_HIVEMIND, "bonus_cast_range"); 4],
                ),
            ),
            ItemModifier {
                stacking: true,
                ..ItemModifier::buff(
                    EffectId(124),
                    Buff::of(
                        Stat::MaxHpPct,
                        [-int(&ITEM_HELM_OF_THE_HIVEMIND, "hp_loss_pct"); 4],
                    ),
                )
            },
        ],
        ..neutral_from(&ITEM_HELM_OF_THE_HIVEMIND)
    },
    carried_neutral(
        &ITEM_DEZUN_BLOODRITE,
        Carried {
            aoe_pct: int(&ITEM_DEZUN_BLOODRITE, "aoe_pct"),
            ..NOTHING
        },
    ),
    neutral_from(&ITEM_CONJURERS_CATALYST),
    carried_neutral(
        &ITEM_GIANTS_RING,
        Carried {
            unobstructed: true,
            ..NOTHING
        },
    ),
    // Book of the Dead: Greater Demonic Summoning, two Warriors and two Archers.
    ItemDef {
        aim: Some(Aim::Own),
        immediate: true,
        effect: UseSpec::NeutralActive,
        ..neutral_from(&ITEM_DEMONICON)
    },
    ItemDef {
        aim: Some(Aim::Own),
        immediate: true,
        effect: UseSpec::NeutralActive,
        ..neutral_from(&ITEM_RIFTSHADOW_PRISM)
    },
    // Tier 4 enchantments.
    carried_neutral(
        &ITEM_ENHANCEMENT_TIMELESS,
        Carried {
            spell_amp_pct: int(&ITEM_ENHANCEMENT_TIMELESS, "spell_amp"),
            debuff_amp_pct: int(&ITEM_ENHANCEMENT_TIMELESS, "debuff_amp"),
            ..NOTHING
        },
    ),
    carried_neutral(
        &ITEM_ENHANCEMENT_EVOLVED,
        Carried {
            primary_stat: int(&ITEM_ENHANCEMENT_EVOLVED, "primary_stat"),
            primary_stat_universal: int(&ITEM_ENHANCEMENT_EVOLVED, "primary_stat_universal"),
            bonus_potency_pct: int(&ITEM_ENHANCEMENT_EVOLVED, "bonus_potency"),
            ..NOTHING
        },
    ),
    carried_neutral(
        &ITEM_ENHANCEMENT_FLEETFOOTED,
        Carried {
            // Fleetfooted: "Does not stack with Movement Speed bonuses from boots".
            move_speed: int(&ITEM_ENHANCEMENT_FLEETFOOTED, "movespeed"),
            ..NOTHING
        },
    ),
    carried_neutral(
        &ITEM_ENHANCEMENT_VAMPIRIC,
        Carried {
            lifesteal_pct: int(&ITEM_ENHANCEMENT_VAMPIRIC, "attack_lifesteal"),
            spell_lifesteal_pct: int(&ITEM_ENHANCEMENT_VAMPIRIC, "spell_lifesteal"),
            night_vision: int(&ITEM_ENHANCEMENT_VAMPIRIC, "bonus_night_vision"),
            ..NOTHING
        },
    ),
    carried_neutral(
        &ITEM_ENHANCEMENT_HULKING,
        Carried {
            hp_pct: int(&ITEM_ENHANCEMENT_HULKING, "max_health"),
            max_hp_regen_bp: bp_dec_at(&ITEM_ENHANCEMENT_HULKING, "max_health_regen", 0),
            attack_speed: int(&ITEM_ENHANCEMENT_HULKING, "attack_speed"),
            ..NOTHING
        },
    ),
    carried_neutral(
        &ITEM_ENHANCEMENT_AUDACIOUS,
        Carried {
            attack_speed: int(&ITEM_ENHANCEMENT_AUDACIOUS, "attack_speed"),
            attack_magic_damage: int(&ITEM_ENHANCEMENT_AUDACIOUS, "magic_damage"),
            incoming_damage_pct: int(&ITEM_ENHANCEMENT_AUDACIOUS, "incoming_damage"),
            ..NOTHING
        },
    ),
    carried_neutral(
        &ITEM_ENHANCEMENT_FEVERISH,
        Carried {
            cooldown_cut_bp: bp(&ITEM_ENHANCEMENT_FEVERISH, "cooldown_reduction"),
            mana_pct: -int(&ITEM_ENHANCEMENT_FEVERISH, "max_mana"),
            ..NOTHING
        },
    ),
    carried_neutral(
        &ITEM_ENHANCEMENT_MANIC,
        Carried {
            bat_reduce_pct: int(&ITEM_ENHANCEMENT_MANIC, "bat_reduce"),
            cast_speed_pct: int(&ITEM_ENHANCEMENT_MANIC, "cast_speed"),
            vision_reduce_pct: int(&ITEM_ENHANCEMENT_MANIC, "vision_reduce"),
            ..NOTHING
        },
    ),
    ItemDef {
        limits: ITEM_GRISGRIS.limits,
        aim: Some(Aim::Own),
        charges: 1,
        spends: Spends::One,
        immediate: true,
        effect: UseSpec::GrisGris,
        ..from(&ITEM_GRISGRIS)
    },
    // --- Item Wave A (Tier 0 + Declarative P1) ---
    ItemDef {
        carried: Carried {
            damage_block: Some(block(&ITEM_STOUT_SHIELD, "damage_block_melee")),
            ..NOTHING
        },
        ranged: Some(Carried {
            damage_block: Some(block(&ITEM_STOUT_SHIELD, "damage_block_ranged")),
            ..NOTHING
        }),
        ..from(&ITEM_STOUT_SHIELD)
    },
    ItemDef {
        carried: Carried {
            attributes: points(
                Attribute::Agility,
                int(&ITEM_ORB_OF_CORROSION, "bonus_agility"),
            ),
            ..NOTHING
        },
        on_attack: Some(OnAttack {
            effect: EffectId(171),
            ticks: ticks(&ITEM_ORB_OF_CORROSION, "duration"),
            armor: armor_taken(&ITEM_ORB_OF_CORROSION, "corruption_armor"),
            dps: 0,
            beat_ticks: 0,
            slow_pct: -int(&ITEM_ORB_OF_CORROSION, "slow_melee"),
            ranged_slow_pct: -int(&ITEM_ORB_OF_CORROSION, "slow_ranged"),
            restoration_cut_pct: int(&ITEM_ORB_OF_CORROSION, "heal_reduction"),
            affects: Affects::EnemyUnits,
            pierces_immunity: true,
            by_illusions: true,
            armor_uses_potency: ITEM_ORB_OF_CORROSION.potent("corruption_armor"),
            melee_slow_uses_potency: ITEM_ORB_OF_CORROSION.potent("slow_melee"),
            ranged_slow_uses_potency: ITEM_ORB_OF_CORROSION.potent("slow_ranged"),
            restoration_uses_potency: ITEM_ORB_OF_CORROSION.potent("heal_reduction"),
            ..OnAttack::PLAIN
        }),
        ..from(&ITEM_ORB_OF_CORROSION)
    },
    ItemDef {
        carried: Carried {
            attributes: points(Attribute::Strength, int(&ITEM_SATANIC, "bonus_strength")),
            damage: int(&ITEM_SATANIC, "bonus_damage"),
            lifesteal_pct: int(&ITEM_SATANIC, "lifesteal_percent"),
            ..NOTHING
        },
        modifiers: &[ItemModifier {
            ticks: ticks(&ITEM_SATANIC, "unholy_duration"),
            ..ItemModifier::buff(
                EffectId(172),
                Buff::of(
                    Stat::LifestealPct,
                    [int(&ITEM_SATANIC, "unholy_lifesteal_percent"); 4],
                ),
            )
        }],
        aim: Some(Aim::Own),
        immediate: true,
        effect: UseSpec::Support(AreaSupport {
            dispel_self: true,
            reaches: Reach::Bearer,
            grants: &[0],
            ..AreaSupport::recovery(0, 0, 0)
        }),
        ..from(&ITEM_SATANIC)
    },
    from(&ITEM_RECIPE_REFRESHER),
    ItemDef {
        carried: Carried {
            hp_regen: regen(&ITEM_REFRESHER, "bonus_health_regen"),
            mana_regen: regen(&ITEM_REFRESHER, "bonus_mana_regen"),
            ..NOTHING
        },
        shared_wait: true,
        cooldown_in_inventory: ITEM_REFRESHER.cooldown_in_inventory,
        aim: Some(Aim::Own),
        ignores_channel: true,
        effect: UseSpec::Refresh { items: false },
        ..from(&ITEM_REFRESHER)
    },
    from(&ITEM_RECIPE_BLACK_KING_BAR),
    ItemDef {
        carried: Carried {
            attributes: points(
                Attribute::Strength,
                int(&ITEM_BLACK_KING_BAR, "bonus_strength"),
            ),
            damage: int(&ITEM_BLACK_KING_BAR, "bonus_damage"),
            ..NOTHING
        },
        modifiers: &[ItemModifier {
            ticks: val_at(&ITEM_BLACK_KING_BAR, "duration", 0).secs().ticks(),
            duration_tiers: &[
                val_at(&ITEM_BLACK_KING_BAR, "duration", 0).secs().ticks(),
                val_at(&ITEM_BLACK_KING_BAR, "duration", 1).secs().ticks(),
                val_at(&ITEM_BLACK_KING_BAR, "duration", 2).secs().ticks(),
            ],
            debuff_immune: true,
            ..ItemModifier::buff(
                crate::ITEM_DEBUFF_IMMUNITY_EFFECT,
                Buff::of(
                    Stat::MagicResistPct,
                    [int(&ITEM_BLACK_KING_BAR, "spell_reduce"); 4],
                ),
            )
        }],
        aim: Some(Aim::Own),
        immediate: true,
        effect: UseSpec::Support(AreaSupport {
            dispel_self: true,
            reaches: Reach::Bearer,
            grants: &[0],
            ..AreaSupport::recovery(0, 0, 0)
        }),
        ..from(&ITEM_BLACK_KING_BAR)
    },
    from(&ITEM_RECIPE_BLADE_MAIL),
    ItemDef {
        carried: Carried {
            damage: int(&ITEM_BLADE_MAIL, "bonus_damage"),
            armor: armor(&ITEM_BLADE_MAIL, "bonus_armor"),
            attack_return_hero: int(&ITEM_BLADE_MAIL, "passive_reflection_constant"),
            attack_return_creep: int(&ITEM_BLADE_MAIL, "passive_reflection_constant"),
            attack_return_pct: int(&ITEM_BLADE_MAIL, "passive_reflection_pct"),
            ..NOTHING
        },
        modifiers: &[ItemModifier {
            ticks: ticks(&ITEM_BLADE_MAIL, "duration"),
            ..ItemModifier::buff(
                EffectId(174),
                Buff::of(
                    Stat::DamageReturnPct,
                    [int(&ITEM_BLADE_MAIL, "active_reflection_pct"); 4],
                ),
            )
        }],
        aim: Some(Aim::Own),
        immediate: true,
        ignores_channel: true,
        effect: UseSpec::Support(AreaSupport {
            reaches: Reach::Bearer,
            grants: &[0],
            ..AreaSupport::recovery(0, 0, 0)
        }),
        ..from(&ITEM_BLADE_MAIL)
    },
    ItemDef {
        carried: Carried {
            hp: int(&ITEM_BLOODSTONE, "bonus_health"),
            mana: int(&ITEM_BLOODSTONE, "bonus_mana"),
            attributes: points(
                Attribute::Intelligence,
                int(&ITEM_BLOODSTONE, "bonus_intellect"),
            ),
            spell_lifesteal_pct: int(&ITEM_BLOODSTONE, "spell_lifesteal"),
            ..NOTHING
        },
        modifiers: &[
            ItemModifier {
                buff_family: Some(SPELL_WEAKNESS),
                ..ItemModifier::buff(
                    SPELL_WEAKNESS,
                    Buff::of(
                        Stat::SpellAmpTakenPct,
                        [int(&ITEM_BLOODSTONE, "aura_spell_vulnerability"); 4],
                    ),
                )
            },
            ItemModifier {
                ticks: ticks(&ITEM_BLOODSTONE, "buff_duration"),
                ..ItemModifier::buff(
                    EffectId(175),
                    // 70% spell lifesteal while active in all [LOC
                    // DOTA_Tooltip_ability_item_bloodstone_Description]: the active tops the
                    // carried 20% up to it rather than adding 70 more.
                    Buff::of(
                        Stat::SpellLifestealPct,
                        [int(&ITEM_BLOODSTONE, "spell_lifesteal_while_active")
                            - int(&ITEM_BLOODSTONE, "spell_lifesteal"); 4],
                    ),
                )
            },
        ],
        auras: &[ItemAura::enemies(0, int(&ITEM_BLOODSTONE, "aura_radius"))],
        aim: Some(Aim::Own),
        immediate: true,
        effect: UseSpec::Support(AreaSupport {
            reaches: Reach::Bearer,
            grants: &[1],
            ..AreaSupport::recovery(0, 0, 0)
        }),
        ..from(&ITEM_BLOODSTONE)
    },
    ItemDef {
        carried: Carried {
            armor: armor(&ITEM_RISTULS_DEVOTION, "armor"),
            mana_regen: regen(&ITEM_RISTULS_DEVOTION, "mana_regen"),
            ..NOTHING
        },
        modifiers: &[ItemModifier {
            supersedes: &[EffectId(103), VLADMIR_AURA],
            ..ItemModifier::buff(
                RISTULS_AURA,
                Buff::many(&[
                    (Stat::Armor, [int(&ITEM_RISTULS_DEVOTION, "armor_aura"); 4]),
                    (
                        Stat::ManaRegen,
                        [ITEM_RISTULS_DEVOTION.first("mana_regen_aura").hundredths(); 4],
                    ),
                    (
                        Stat::LifestealPct,
                        [int(&ITEM_RISTULS_DEVOTION, "lifesteal_aura"); 4],
                    ),
                    (
                        Stat::SpellLifestealPct,
                        [int(&ITEM_RISTULS_DEVOTION, "spell_lifesteal_aura"); 4],
                    ),
                    (
                        Stat::DamagePct,
                        [int(&ITEM_RISTULS_DEVOTION, "damage_aura"); 4],
                    ),
                ]),
            )
        }],
        auras: &[ItemAura::allies(
            0,
            int(&ITEM_RISTULS_DEVOTION, "aura_radius"),
        )],
        ..from(&ITEM_RISTULS_DEVOTION)
    },
    from(&ITEM_RECIPE_VEIL_OF_DISCORD),
    ItemDef {
        carried: Carried {
            hp: int(&ITEM_VEIL_OF_DISCORD, "bonus_health"),
            attributes: points(
                Attribute::Intelligence,
                int(&ITEM_VEIL_OF_DISCORD, "bonus_intellect"),
            ),
            spell_lifesteal_pct: int(&ITEM_VEIL_OF_DISCORD, "spell_lifesteal"),
            ..NOTHING
        },
        modifiers: &[ItemModifier {
            ticks: ticks(&ITEM_VEIL_OF_DISCORD, "resist_debuff_duration"),
            buff_family: Some(SPELL_WEAKNESS),
            priority: 1,
            basic_dispel: true,
            ..ItemModifier::buff(
                EffectId(178),
                Buff::of(
                    Stat::SpellAmpTakenPct,
                    [int(&ITEM_VEIL_OF_DISCORD, "spell_amp"); 4],
                ),
            )
        }],
        aim: Some(Aim::Own),
        immediate: true,
        ignores_channel: true,
        effect: UseSpec::AreaEffect(AreaEffectSpec {
            radius: int(&ITEM_VEIL_OF_DISCORD, "debuff_radius"),
            pierces_immunity: false,
            projectile_speed: None,
            disjointable: false,
            enemy_grants: &[0],
        }),
        ..from(&ITEM_VEIL_OF_DISCORD)
    },
    ItemDef {
        carried: Carried {
            damage: int(&ITEM_MASK_OF_MADNESS, "bonus_damage"),
            attack_speed: int(&ITEM_MASK_OF_MADNESS, "bonus_attack_speed"),
            lifesteal_pct: int(&ITEM_MASK_OF_MADNESS, "lifesteal_percent"),
            ..NOTHING
        },
        modifiers: &[ItemModifier {
            ticks: ticks(&ITEM_MASK_OF_MADNESS, "berserk_duration"),
            basic_dispel: true,
            control: Some(Control::Silence),
            ranged_buff: Some(Buff::many(&[
                (
                    Stat::AttackSpeed,
                    [int(&ITEM_MASK_OF_MADNESS, "berserk_bonus_attack_speed"); 4],
                ),
                (
                    Stat::MovePct,
                    [int(&ITEM_MASK_OF_MADNESS, "berserk_bonus_movement_speed"); 4],
                ),
                (
                    Stat::Armor,
                    [-int(&ITEM_MASK_OF_MADNESS, "berserk_armor_reduction"); 4],
                ),
                (
                    Stat::SlowResistPct,
                    [int(&ITEM_MASK_OF_MADNESS, "berserk_slow_resist"); 4],
                ),
            ])),
            ..ItemModifier::buff(
                EffectId(179),
                Buff::many(&[
                    (
                        Stat::AttackSpeed,
                        [int(&ITEM_MASK_OF_MADNESS, "berserk_bonus_attack_speed"); 4],
                    ),
                    (
                        Stat::MovePct,
                        [int(&ITEM_MASK_OF_MADNESS, "berserk_bonus_movement_speed_melee"); 4],
                    ),
                    (
                        Stat::Armor,
                        [-int(&ITEM_MASK_OF_MADNESS, "berserk_armor_reduction"); 4],
                    ),
                    (
                        Stat::SlowResistPct,
                        [int(&ITEM_MASK_OF_MADNESS, "berserk_slow_resist_melee"); 4],
                    ),
                ]),
            )
        }],
        aim: Some(Aim::Own),
        immediate: true,
        ignores_channel: true,
        effect: UseSpec::Support(AreaSupport {
            reaches: Reach::Bearer,
            grants: &[0],
            ..AreaSupport::recovery(0, 0, 0)
        }),
        ..from(&ITEM_MASK_OF_MADNESS)
    },
    from(&ITEM_RECIPE_CRIMSON_GUARD),
    ItemDef {
        carried: Carried {
            damage_block: Some(block(&ITEM_CRIMSON_GUARD, "block_damage_melee")),
            ..CRIMSON_GUARD
        },
        ranged: Some(Carried {
            damage_block: Some(block(&ITEM_CRIMSON_GUARD, "block_damage_ranged")),
            ..CRIMSON_GUARD
        }),
        modifiers: &[
            ItemModifier {
                superseded_by: &[ASSAULT_ARMOR_AURA, VLADMIR_AURA, RISTULS_AURA],
                ..ItemModifier::buff(
                    EffectId(103),
                    Buff::of(
                        Stat::Armor,
                        [int(&ITEM_CRIMSON_GUARD, "bonus_aoe_armor"); 4],
                    ),
                )
            },
            ItemModifier {
                ticks: ticks(&ITEM_CRIMSON_GUARD, "duration"),
                basic_dispel: true,
                active_damage_block: Some(ActiveBlock {
                    flat: int(&ITEM_CRIMSON_GUARD, "block_damage_active"),
                    caster_max_hp_bp: hundredths_bp(&ITEM_CRIMSON_GUARD, "max_hp_pct"),
                    ranged_penalty: int(&ITEM_CRIMSON_GUARD, "block_penalty_ranged"),
                }),
                ..ItemModifier::buff(EffectId(180), Buff::many(&[]))
            },
            ItemModifier {
                lockout_family: Some(EffectId(181)),
                ..ItemModifier::buff(EffectId(181), Buff::many(&[]))
            },
        ],
        auras: &[ItemAura::allies(0, int(&ITEM_CRIMSON_GUARD, "aura_radius"))],
        aim: Some(Aim::Own),
        immediate: true,
        effect: UseSpec::Support(AreaSupport {
            grants: &[1],
            lockout: if int(&ITEM_CRIMSON_GUARD, "add_nostack_debuff") != 0 {
                Some(2)
            } else {
                None
            },
            lockout_margin: rules::TICKS_PER_SECOND,
            // Build 6997: the Guard skips creeps and summons standing in its radius.
            reaches: Reach::HeroesAndBuildings,
            ..AreaSupport::recovery(int(&ITEM_CRIMSON_GUARD, "bonus_aoe_radius"), 0, 0)
        }),
        ..from(&ITEM_CRIMSON_GUARD)
    },
    from(&ITEM_RECIPE_PAVISE),
    ItemDef {
        carried: Carried {
            armor: armor(&ITEM_PAVISE, "bonus_armor"),
            mana: int(&ITEM_PAVISE, "bonus_mana"),
            hp: int(&ITEM_PAVISE, "bonus_health"),
            ..NOTHING
        },
        modifiers: &[ItemModifier {
            ticks: ticks(&ITEM_PAVISE, "duration"),
            basic_dispel: true,
            barrier: Some(ItemBarrier {
                kind: DamageKind::Physical,
                amount: int(&ITEM_PAVISE, "absorb_amount"),
            }),
            ..ItemModifier::buff(EffectId(182), Buff::many(&[]))
        }],
        aim: Some(Aim::Unit),
        immediate: true,
        effect: UseSpec::TargetEffect(TargetEffectSpec {
            team: ItemTargetTeam::Ally,
            pierces_immunity: false,
            projectile_speed: None,
            disjointable: false,
            enemy_grants: &[],
            ally_grants: &[0],
            self_grants: &[],
            enemy_damage: None,
        }),
        ..from(&ITEM_PAVISE)
    },
    from(&ITEM_RECIPE_SOLAR_CREST),
    ItemDef {
        carried: Carried {
            armor: armor(&ITEM_SOLAR_CREST, "bonus_armor"),
            mana: int(&ITEM_SOLAR_CREST, "bonus_mana"),
            hp: int(&ITEM_SOLAR_CREST, "bonus_health"),
            lace_speed: int(&ITEM_SOLAR_CREST, "self_movement_speed"),
            ..NOTHING
        },
        modifiers: &[
            ItemModifier {
                ticks: ticks(&ITEM_SOLAR_CREST, "duration"),
                basic_dispel: true,
                barrier: Some(ItemBarrier {
                    kind: DamageKind::Physical,
                    amount: int(&ITEM_SOLAR_CREST, "absorb_amount"),
                }),
                ..ItemModifier::buff(
                    EffectId(183),
                    Buff::many(&[
                        (
                            Stat::MovePct,
                            [int(&ITEM_SOLAR_CREST, "target_movement_speed"); 4],
                        ),
                        (
                            Stat::AttackSpeed,
                            [int(&ITEM_SOLAR_CREST, "target_attack_speed"); 4],
                        ),
                        (Stat::Armor, [int(&ITEM_SOLAR_CREST, "target_armor"); 4]),
                    ]),
                )
            },
            ItemModifier {
                ticks: ticks(&ITEM_SOLAR_CREST, "duration"),
                basic_dispel: true,
                barrier: Some(ItemBarrier {
                    kind: DamageKind::Physical,
                    amount: int(&ITEM_SOLAR_CREST, "absorb_amount")
                        * int(&ITEM_SOLAR_CREST, "self_efficacy")
                        / 100,
                }),
                ..ItemModifier::buff(
                    EffectId(183),
                    Buff::many(&[
                        (
                            Stat::MovePct,
                            [int(&ITEM_SOLAR_CREST, "target_movement_speed")
                                * int(&ITEM_SOLAR_CREST, "self_efficacy")
                                / 100; 4],
                        ),
                        (
                            Stat::AttackSpeed,
                            [int(&ITEM_SOLAR_CREST, "target_attack_speed")
                                * int(&ITEM_SOLAR_CREST, "self_efficacy")
                                / 100; 4],
                        ),
                        (
                            Stat::Armor,
                            [int(&ITEM_SOLAR_CREST, "target_armor")
                                * int(&ITEM_SOLAR_CREST, "self_efficacy")
                                / 100; 4],
                        ),
                    ]),
                )
            },
        ],
        aim: Some(Aim::Unit),
        immediate: true,
        effect: UseSpec::TargetEffect(TargetEffectSpec {
            team: ItemTargetTeam::Ally,
            pierces_immunity: false,
            projectile_speed: None,
            disjointable: false,
            enemy_grants: &[],
            ally_grants: &[0],
            self_grants: &[1],
            enemy_damage: None,
        }),
        ..from(&ITEM_SOLAR_CREST)
    },
    from(&ITEM_RECIPE_HEAVENS_HALBERD),
    ItemDef {
        carried: Carried {
            attributes: points(
                Attribute::Strength,
                int(&ITEM_HEAVENS_HALBERD, "bonus_strength"),
            ),
            armor: armor(&ITEM_HEAVENS_HALBERD, "bonus_armor"),
            hp_regen: regen(&ITEM_HEAVENS_HALBERD, "bonus_health_regen"),
            ..NOTHING
        },
        modifiers: &[ItemModifier {
            ticks: ticks(&ITEM_HEAVENS_HALBERD, "disarm_melee"),
            control: Some(Control::Disarm),
            ..ItemModifier::buff(EffectId(184), Buff::many(&[]))
        }],
        aim: Some(Aim::Unit),
        effect: UseSpec::TargetEffect(TargetEffectSpec {
            team: ItemTargetTeam::Enemy,
            pierces_immunity: false,
            projectile_speed: None,
            disjointable: false,
            enemy_grants: &[0],
            ally_grants: &[],
            self_grants: &[],
            enemy_damage: None,
        }),
        ..from(&ITEM_HEAVENS_HALBERD)
    },
    from(&ITEM_RECIPE_SKYPIERCER),
    ItemDef {
        carried: Carried {
            attributes: points(Attribute::Strength, int(&ITEM_SKYPIERCER, "bonus_strength")),
            armor: armor(&ITEM_SKYPIERCER, "bonus_armor"),
            hp_regen: regen(&ITEM_SKYPIERCER, "bonus_health_regen"),
            slow_resist_bp: bp(&ITEM_SKYPIERCER, "slow_resistance"),
            restoration_amp_bp: bp(&ITEM_SKYPIERCER, "hp_regen_amp"),
            evasion: odds(&ITEM_SKYPIERCER, "bonus_evasion"),
            ..NOTHING
        },
        proximity_cooldown: Some(ProximityCooldown {
            radius: int(&ITEM_SKYPIERCER, "close_radius"),
            accel_pct: int(&ITEM_SKYPIERCER, "buff_cooldown_acceleration_pct"),
        }),
        modifiers: &[ItemModifier {
            ticks: ticks(&ITEM_SKYPIERCER, "disarm_duration"),
            control: Some(Control::Disarm),
            ..ItemModifier::buff(EffectId(184), Buff::many(&[]))
        }],
        aim: Some(Aim::Unit),
        effect: UseSpec::TargetEffect(TargetEffectSpec {
            team: ItemTargetTeam::Enemy,
            pierces_immunity: false,
            projectile_speed: None,
            disjointable: false,
            enemy_grants: &[0],
            ally_grants: &[],
            self_grants: &[],
            enemy_damage: None,
        }),
        ..from(&ITEM_SKYPIERCER)
    },
    from(&ITEM_RECIPE_ROD_OF_ATOS),
    ItemDef {
        carried: Carried {
            attributes: points(
                Attribute::Intelligence,
                int(&ITEM_ROD_OF_ATOS, "bonus_intellect"),
            ),
            hp: int(&ITEM_ROD_OF_ATOS, "bonus_hp"),
            ..NOTHING
        },
        modifiers: &[ItemModifier {
            ticks: ticks(&ITEM_ROD_OF_ATOS, "duration"),
            basic_dispel: true,
            control: Some(Control::Root),
            ..ItemModifier::buff(EffectId(185), Buff::many(&[]))
        }],
        aim: Some(Aim::Unit),
        effect: UseSpec::TargetEffect(TargetEffectSpec {
            team: ItemTargetTeam::Enemy,
            pierces_immunity: false,
            // Dota's Cripple projectile speed (not exposed in AbilityValues).
            projectile_speed: Some(1750),
            disjointable: true,
            enemy_grants: &[0],
            ally_grants: &[],
            self_grants: &[],
            enemy_damage: None,
        }),
        ..from(&ITEM_ROD_OF_ATOS)
    },
    from(&ITEM_RECIPE_GUNGIR),
    ItemDef {
        carried: Carried {
            hp: int(&ITEM_GUNGIR, "bonus_hp"),
            mana: int(&ITEM_GUNGIR, "bonus_mana"),
            attributes: points(
                Attribute::Intelligence,
                int(&ITEM_GUNGIR, "bonus_intellect"),
            ),
            aoe_bonus: int(&ITEM_GUNGIR, "bonus_aoe"),
            ..NOTHING
        },
        modifiers: &[ItemModifier {
            ticks: ticks(&ITEM_GUNGIR, "duration"),
            basic_dispel: true,
            control: Some(Control::Root),
            ..ItemModifier::buff(EffectId(185), Buff::many(&[]))
        }],
        aim: Some(Aim::Point),
        effect: UseSpec::AreaEffect(AreaEffectSpec {
            radius: int(&ITEM_GUNGIR, "radius"),
            pierces_immunity: false,
            // Dota's Eternal Chains projectile speed (not exposed in AbilityValues).
            projectile_speed: Some(1900),
            disjointable: true,
            enemy_grants: &[0],
        }),
        ..from(&ITEM_GUNGIR)
    },
    from(&ITEM_RECIPE_SHEEPSTICK),
    ItemDef {
        carried: Carried {
            attributes: points(
                Attribute::Intelligence,
                int(&ITEM_SHEEPSTICK, "bonus_intellect"),
            ),
            mana_regen: regen(&ITEM_SHEEPSTICK, "bonus_mana_regen"),
            ..NOTHING
        },
        modifiers: &[ItemModifier {
            ticks: ticks(&ITEM_SHEEPSTICK, "sheep_duration"),
            hex_movespeed: Some(int(&ITEM_SHEEPSTICK, "sheep_movement_speed")),
            ..ItemModifier::buff(crate::SCYTHE_HEX_EFFECT, Buff::many(&[]))
        }],
        aim: Some(Aim::Unit),
        effect: UseSpec::TargetEffect(TargetEffectSpec {
            team: ItemTargetTeam::Enemy,
            pierces_immunity: false,
            projectile_speed: None,
            disjointable: false,
            enemy_grants: &[0],
            ally_grants: &[],
            self_grants: &[],
            enemy_damage: None,
        }),
        ..from(&ITEM_SHEEPSTICK)
    },
    from(&ITEM_RECIPE_ABYSSAL_BLADE),
    ItemDef {
        carried: Carried {
            strikes: &[bash(&ITEM_ABYSSAL_BLADE, "bash_chance_melee")],
            ..ABYSSAL_BLADE
        },
        ranged: Some(Carried {
            strikes: &[bash(&ITEM_ABYSSAL_BLADE, "bash_chance_ranged")],
            ..ABYSSAL_BLADE
        }),
        modifiers: &[ItemModifier {
            ticks: ticks(&ITEM_ABYSSAL_BLADE, "stun_duration"),
            pierces_immunity: true,
            control: Some(Control::Stun),
            ..ItemModifier::buff(EffectId(187), Buff::many(&[]))
        }],
        aim: Some(Aim::Unit),
        effect: UseSpec::TargetEffect(TargetEffectSpec {
            team: ItemTargetTeam::Enemy,
            pierces_immunity: true,
            projectile_speed: None,
            disjointable: false,
            enemy_grants: &[0],
            ally_grants: &[],
            self_grants: &[],
            enemy_damage: Some(EffectDamage {
                base: int(&ITEM_ABYSSAL_BLADE, "bonus_chance_damage"),
                kind: DamageKind::Physical,
                caster_attributes_pct: 0,
            }),
        }),
        ..from(&ITEM_ABYSSAL_BLADE)
    },
    from(&ITEM_RECIPE_ORCHID),
    ItemDef {
        carried: Carried {
            attack_speed: int(&ITEM_ORCHID, "bonus_attack_speed"),
            damage: int(&ITEM_ORCHID, "bonus_damage"),
            mana_regen: regen(&ITEM_ORCHID, "bonus_mana_regen"),
            attributes: points(
                Attribute::Intelligence,
                int(&ITEM_ORCHID, "bonus_intellect"),
            ),
            ..NOTHING
        },
        modifiers: &[ItemModifier {
            ticks: ticks(&ITEM_ORCHID, "silence_duration"),
            basic_dispel: true,
            control: Some(Control::Silence),
            damage_burn_end_pct: int(&ITEM_ORCHID, "silence_damage_percent"),
            ..ItemModifier::buff(EffectId(188), Buff::many(&[]))
        }],
        aim: Some(Aim::Unit),
        effect: UseSpec::TargetEffect(TargetEffectSpec {
            team: ItemTargetTeam::Enemy,
            pierces_immunity: false,
            projectile_speed: None,
            disjointable: false,
            enemy_grants: &[0],
            ally_grants: &[],
            self_grants: &[],
            enemy_damage: None,
        }),
        ..from(&ITEM_ORCHID)
    },
    from(&ITEM_RECIPE_BLOODTHORN),
    ItemDef {
        carried: Carried {
            attributes: points(
                Attribute::Intelligence,
                int(&ITEM_BLOODTHORN, "bonus_intellect"),
            ),
            attack_speed: int(&ITEM_BLOODTHORN, "bonus_attack_speed"),
            mana_regen: regen(&ITEM_BLOODTHORN, "bonus_mana_regen"),
            damage: int(&ITEM_BLOODTHORN, "bonus_damage"),
            ..NOTHING
        },
        modifiers: &[ItemModifier {
            ticks: ticks(&ITEM_BLOODTHORN, "silence_duration"),
            basic_dispel: true,
            control: Some(Control::Silence),
            damage_burn_end_pct: int(&ITEM_BLOODTHORN, "silence_damage_percent"),
            ..ItemModifier::buff(
                EffectId(189),
                Buff::many(&[
                    (
                        Stat::SpellAmpTakenPct,
                        [int(&ITEM_BLOODTHORN, "spell_amp_debuff"); 4],
                    ),
                    (Stat::TrueStrikeTaken, [1; 4]),
                    (
                        Stat::AttackProcHeroMagic,
                        [int(&ITEM_BLOODTHORN, "proc_damage_heroes"); 4],
                    ),
                    (
                        Stat::AttackProcCreepMagic,
                        [int(&ITEM_BLOODTHORN, "proc_damage_creeps"); 4],
                    ),
                ]),
            )
        }],
        aim: Some(Aim::Unit),
        effect: UseSpec::TargetEffect(TargetEffectSpec {
            team: ItemTargetTeam::Enemy,
            pierces_immunity: false,
            projectile_speed: None,
            disjointable: false,
            enemy_grants: &[0],
            ally_grants: &[],
            self_grants: &[],
            enemy_damage: None,
        }),
        ..from(&ITEM_BLOODTHORN)
    },
    from(&ITEM_RECIPE_ETHEREAL_BLADE),
    ItemDef {
        carried: Carried {
            attributes: Attributes {
                strength: Fixed::from_int(int(&ITEM_ETHEREAL_BLADE, "bonus_strength")),
                agility: Fixed::from_int(int(&ITEM_ETHEREAL_BLADE, "bonus_agility")),
                intelligence: Fixed::from_int(int(&ITEM_ETHEREAL_BLADE, "bonus_intellect")),
            },
            ..NOTHING
        },
        modifiers: &[
            ItemModifier {
                ticks: ticks(&ITEM_ETHEREAL_BLADE, "duration"),
                basic_dispel: true,
                ethereal_pct: Some(-int(&ITEM_ETHEREAL_BLADE, "ethereal_damage_bonus")),
                ..ItemModifier::buff(EffectId::GHOST_FORM, Buff::many(&[]))
            },
            ItemModifier {
                ticks: ticks(&ITEM_ETHEREAL_BLADE, "duration"),
                basic_dispel: true,
                ..ItemModifier::buff(
                    EffectId(190),
                    Buff::of(
                        Stat::MovePct,
                        [int(&ITEM_ETHEREAL_BLADE, "blast_movement_slow"); 4],
                    ),
                )
            },
            ItemModifier {
                ticks: ticks(&ITEM_ETHEREAL_BLADE, "duration_ally"),
                basic_dispel: true,
                ethereal_pct: Some(-int(&ITEM_ETHEREAL_BLADE, "ethereal_damage_bonus")),
                ..ItemModifier::buff(EffectId::GHOST_FORM, Buff::many(&[]))
            },
        ],
        aim: Some(Aim::Unit),
        effect: UseSpec::TargetEffect(TargetEffectSpec {
            team: ItemTargetTeam::Both,
            pierces_immunity: false,
            projectile_speed: Some(int(&ITEM_ETHEREAL_BLADE, "projectile_speed")),
            disjointable: true,
            enemy_grants: &[0, 1],
            ally_grants: &[2],
            self_grants: &[],
            enemy_damage: Some(EffectDamage {
                base: int(&ITEM_ETHEREAL_BLADE, "blast_damage_base"),
                kind: DamageKind::Magical,
                caster_attributes_pct: ITEM_ETHEREAL_BLADE
                    .first("blast_stat_multiplier")
                    .hundredths(),
            }),
        }),
        ..from(&ITEM_ETHEREAL_BLADE)
    },
    ItemDef {
        carried: Carried {
            damage: int(&ITEM_NULLIFIER, "bonus_damage"),
            armor: armor(&ITEM_NULLIFIER, "bonus_armor"),
            ..NOTHING
        },
        modifiers: &[ItemModifier {
            ticks: ticks(&ITEM_NULLIFIER, "mute_duration"),
            pierces_immunity: false,
            continuous_dispel: true,
            ..ItemModifier::buff(
                EffectId(191),
                Buff::of(Stat::MovePct, [-int(&ITEM_NULLIFIER, "slow_pct"); 4]),
            )
        }],
        aim: Some(Aim::Unit),
        effect: UseSpec::TargetEffect(TargetEffectSpec {
            team: ItemTargetTeam::Enemy,
            pierces_immunity: true,
            projectile_speed: Some(int(&ITEM_NULLIFIER, "projectile_speed")),
            disjointable: false,
            enemy_grants: &[0],
            ally_grants: &[],
            self_grants: &[],
            enemy_damage: None,
        }),
        ..from(&ITEM_NULLIFIER)
    },
    from(&ITEM_RECIPE_SOUL_RING),
    ItemDef {
        carried: Carried {
            attributes: points(Attribute::Strength, int(&ITEM_SOUL_RING, "bonus_strength")),
            armor: armor(&ITEM_SOUL_RING, "bonus_armor"),
            ..NOTHING
        },
        modifiers: &[ItemModifier {
            ticks: ticks(&ITEM_SOUL_RING, "duration"),
            temp_mana: int(&ITEM_SOUL_RING, "mana_gain"),
            ..ItemModifier::buff(EffectId(192), Buff::many(&[]))
        }],
        aim: Some(Aim::Own),
        immediate: true,
        effect: UseSpec::Support(AreaSupport {
            reaches: Reach::Bearer,
            grants: &[0],
            ..AreaSupport::recovery(0, 0, 0)
        }),
        ..from(&ITEM_SOUL_RING)
    },
    ItemDef {
        carried: Carried {
            attack_speed: int(&ITEM_MOON_SHARD, "bonus_attack_speed"),
            night_vision: int(&ITEM_MOON_SHARD, "bonus_night_vision"),
            ..NOTHING
        },
        aim: Some(Aim::Unit),
        immediate: true,
        charges: 1,
        spends: Spends::One,
        permanent: Some(PermanentItem {
            upgrade: HeroUpgrade::MoonShard,
            on: UpgradeOn::Use,
        }),
        ..from(&ITEM_MOON_SHARD)
    },
    // Item Wave B: Dagon 1–5 (P2) and 9 OnAttack / Purge / Echo Sabre items (P3).
    from(&ITEM_RECIPE_DAGON),
    dagon(&ITEM_DAGON, 0),
    dagon(&ITEM_DAGON_2, 1),
    dagon(&ITEM_DAGON_3, 2),
    dagon(&ITEM_DAGON_4, 3),
    dagon(&ITEM_DAGON_5, 4),
    ItemDef {
        carried: Carried {
            attributes: Attributes::all(int(&ITEM_SKADI, "bonus_all_stats")),
            hp: int(&ITEM_SKADI, "bonus_health"),
            mana: int(&ITEM_SKADI, "bonus_mana"),
            ..NOTHING
        },
        on_attack: Some(OnAttack {
            effect: EffectId::SKADI_SLOW,
            ticks: ticks(&ITEM_SKADI, "cold_duration"),
            slow_pct: -int(&ITEM_SKADI, "cold_slow_melee"),
            ranged_slow_pct: -int(&ITEM_SKADI, "cold_slow_ranged"),
            attack_slow: -int(&ITEM_SKADI, "cold_attack_slow_melee"),
            ranged_attack_slow: -int(&ITEM_SKADI, "cold_attack_slow_ranged"),
            restoration_cut_pct: int(&ITEM_SKADI, "restoration_reduction"),
            affects: Affects::EnemyUnits,
            pierces_immunity: true,
            by_illusions: true,
            melee_slow_uses_potency: ITEM_SKADI.potent("cold_slow_melee"),
            ranged_slow_uses_potency: ITEM_SKADI.potent("cold_slow_ranged"),
            attack_slow_uses_potency: ITEM_SKADI.potent("cold_attack_slow_melee"),
            restoration_uses_potency: ITEM_SKADI.potent("restoration_reduction"),
            ..OnAttack::PLAIN
        }),
        ..from(&ITEM_SKADI)
    },
    ItemDef {
        carried: Carried {
            damage: int(&ITEM_DESOLATOR, "bonus_damage"),
            kill_stack_cap: int(&ITEM_DESOLATOR, "max_damage"),
            ..NOTHING
        },
        on_attack: Some(OnAttack {
            effect: EffectId::DESOLATOR_CORRUPTION,
            ticks: ticks(&ITEM_DESOLATOR, "corruption_duration"),
            armor: armor_taken(&ITEM_DESOLATOR, "corruption_armor"),
            affects: Affects::Everything,
            pierces_immunity: pierces_immunity(&ITEM_DESOLATOR),
            by_illusions: true,
            armor_uses_potency: ITEM_DESOLATOR.potent("corruption_armor"),
            kill_stack_damage: int(&ITEM_DESOLATOR, "bonus_damage_per_kill"),
            assist_stack_damage: int(&ITEM_DESOLATOR, "bonus_damage_per_assist"),
            max_stack_damage: int(&ITEM_DESOLATOR, "max_damage"),
            ..OnAttack::PLAIN
        }),
        ..from(&ITEM_DESOLATOR)
    },
    ItemDef {
        carried: Carried {
            magic_resist_bp: magic_resist(&ITEM_MAGE_SLAYER, "bonus_magical_armor"),
            hp_regen: regen(&ITEM_MAGE_SLAYER, "bonus_health_regen"),
            mana_regen: regen(&ITEM_MAGE_SLAYER, "bonus_mana_regen"),
            damage: int(&ITEM_MAGE_SLAYER, "bonus_damage"),
            ..NOTHING
        },
        on_attack: Some(OnAttack {
            effect: EffectId::MAGE_SLAYER_DEBUFF,
            ticks: ticks(&ITEM_MAGE_SLAYER, "duration"),
            dps: int(&ITEM_MAGE_SLAYER, "dps"),
            beat_ticks: rules::TICKS_PER_SECOND / 2,
            lethal_dps: true,
            // Build 6997: 18 a beat at 0 armor and 50% magic resistance, 7 at 25 armor.
            physical_dps: true,
            spell_amp_debuff_pct: int(&ITEM_MAGE_SLAYER, "spell_amp_debuff"),
            spell_amp_debuff_uses_potency: ITEM_MAGE_SLAYER.potent("spell_amp_debuff"),
            affects: Affects::EnemyUnits,
            pierces_immunity: false,
            by_illusions: true,
            ..OnAttack::PLAIN
        }),
        ..from(&ITEM_MAGE_SLAYER)
    },
    from(&ITEM_RECIPE_WITCH_BLADE),
    ItemDef {
        carried: Carried {
            attributes: points(
                Attribute::Intelligence,
                int(&ITEM_WITCH_BLADE, "bonus_intellect"),
            ),
            attack_speed: int(&ITEM_WITCH_BLADE, "bonus_attack_speed"),
            mana_regen: regen(&ITEM_WITCH_BLADE, "bonus_mana_regen"),
            armor: armor(&ITEM_WITCH_BLADE, "bonus_armor"),
            projectile_speed_bonus: int(&ITEM_WITCH_BLADE, "projectile_speed"),
            ..NOTHING
        },
        on_attack: Some(OnAttack {
            effect: EffectId::WITCH_BLADE_SLOW,
            ticks: ticks(&ITEM_WITCH_BLADE, "slow_duration"),
            beat_ticks: rules::TICKS_PER_SECOND,
            slow_pct: int(&ITEM_WITCH_BLADE, "slow"),
            ranged_slow_pct: int(&ITEM_WITCH_BLADE, "slow"),
            int_dps_milli: ITEM_WITCH_BLADE.first("int_damage_multiplier").0,
            lethal_dps: true,
            true_strike_on_proc: true,
            affects: Affects::EnemyUnits,
            pierces_immunity: false,
            by_illusions: false,
            melee_slow_uses_potency: ITEM_WITCH_BLADE.potent("slow"),
            ranged_slow_uses_potency: ITEM_WITCH_BLADE.potent("slow"),
            ..OnAttack::PLAIN
        }),
        ..from(&ITEM_WITCH_BLADE)
    },
    from(&ITEM_RECIPE_DEVASTATOR),
    ItemDef {
        carried: Carried {
            attributes: points(
                Attribute::Intelligence,
                int(&ITEM_DEVASTATOR, "bonus_intellect"),
            ),
            attack_speed: int(&ITEM_DEVASTATOR, "bonus_attack_speed"),
            armor: armor(&ITEM_DEVASTATOR, "bonus_armor"),
            mana_regen: regen(&ITEM_DEVASTATOR, "bonus_mana_regen"),
            projectile_speed_bonus: int(&ITEM_DEVASTATOR, "projectile_speed"),
            ..NOTHING
        },
        on_attack: Some(OnAttack {
            effect: EffectId::DEVASTATOR_SLOW,
            ticks: ticks(&ITEM_DEVASTATOR, "slow_duration"),
            beat_ticks: rules::TICKS_PER_SECOND,
            slow_pct: int(&ITEM_DEVASTATOR, "slow"),
            ranged_slow_pct: int(&ITEM_DEVASTATOR, "slow"),
            int_dps_milli: ITEM_DEVASTATOR.first("int_damage_multiplier").0,
            lethal_dps: true,
            true_strike_on_proc: true,
            magic_resist_cut_pct: int(&ITEM_DEVASTATOR, "active_mres_reduction"),
            magic_resist_cut_ticks: ticks(&ITEM_DEVASTATOR, "reduction_duration"),
            magic_resist_cut_effect: Some(EffectId::DEVASTATOR_MAGIC_RESIST),
            magic_resist_cut_uses_potency: ITEM_DEVASTATOR.potent("active_mres_reduction"),
            affects: Affects::EnemyUnits,
            pierces_immunity: pierces_immunity(&ITEM_DEVASTATOR),
            by_illusions: false,
            melee_slow_uses_potency: ITEM_DEVASTATOR.potent("slow"),
            ranged_slow_uses_potency: ITEM_DEVASTATOR.potent("slow"),
            ..OnAttack::PLAIN
        }),
        ..from(&ITEM_DEVASTATOR)
    },
    from(&ITEM_RECIPE_HYDRAS_BREATH),
    ItemDef {
        carried: HYDRAS_BREATH,
        ranged: Some(Carried {
            strikes: &[HYDRAS_SPLITSHOT],
            ..HYDRAS_BREATH
        }),
        on_attack: Some(OnAttack {
            effect: EffectId::HYDRAS_BREATH_POISON,
            ticks: ticks(&ITEM_HYDRAS_BREATH, "poison_duration"),
            max_hp_dps_milli: ITEM_HYDRAS_BREATH.first("poison_damage_per_second").0,
            beat_ticks: rules::TICKS_PER_SECOND,
            lethal_dps: true,
            affects: Affects::EnemyUnits,
            pierces_immunity: false,
            by_illusions: true,
            ..OnAttack::PLAIN
        }),
        ..from(&ITEM_HYDRAS_BREATH)
    },
    from(&ITEM_RECIPE_DIFFUSAL_BLADE),
    ItemDef {
        carried: Carried {
            attributes: Attributes {
                strength: Fixed::ZERO,
                agility: Fixed::from_int(int(&ITEM_DIFFUSAL_BLADE, "bonus_agility")),
                intelligence: Fixed::from_int(int(&ITEM_DIFFUSAL_BLADE, "bonus_intellect")),
            },
            ..NOTHING
        },
        aim: Some(Aim::Unit),
        effect: UseSpec::Purge {
            enemy_ticks: ticks(&ITEM_DIFFUSAL_BLADE, "purge_slow_duration"),
            enemy_rate: byte(&ITEM_DIFFUSAL_BLADE, "purge_rate"),
            ally_ticks: 0,
            ally_speed_pct: 0,
            ally_rate: 0,
            allow_ally: false,
            radius: 0,
        },
        on_attack: Some(OnAttack {
            effect: EffectId::DIFFUSAL_BLADE_SLOW,
            mana_burn: int(&ITEM_DIFFUSAL_BLADE, "feedback_mana_burn"),
            mana_burn_uses_potency: ITEM_DIFFUSAL_BLADE.potent("feedback_mana_burn"),
            damage_per_burn_milli: ITEM_DIFFUSAL_BLADE.first("damage_per_burn").0,
            affects: Affects::EnemyUnits,
            pierces_immunity: false,
            by_illusions: true,
            ..OnAttack::PLAIN
        }),
        ..from(&ITEM_DIFFUSAL_BLADE)
    },
    from(&ITEM_RECIPE_DISPERSER),
    ItemDef {
        carried: Carried {
            attributes: Attributes {
                strength: Fixed::ZERO,
                agility: Fixed::from_int(int(&ITEM_DISPERSER, "bonus_agility")),
                intelligence: Fixed::from_int(int(&ITEM_DISPERSER, "bonus_intellect")),
            },
            ..NOTHING
        },
        aim: Some(Aim::Unit),
        effect: UseSpec::Purge {
            enemy_ticks: ticks(&ITEM_DISPERSER, "enemy_effect_duration"),
            enemy_rate: byte(&ITEM_DISPERSER, "purge_rate"),
            ally_ticks: ticks(&ITEM_DISPERSER, "ally_effect_duration"),
            ally_speed_pct: int(&ITEM_DISPERSER, "phase_movement_speed"),
            ally_rate: byte(&ITEM_DISPERSER, "movement_speed_buff_rate"),
            allow_ally: true,
            radius: 0,
        },
        on_attack: Some(OnAttack {
            effect: EffectId::DIFFUSAL_BLADE_SLOW,
            mana_burn: int(&ITEM_DISPERSER, "feedback_mana_burn"),
            mana_burn_uses_potency: ITEM_DISPERSER.potent("feedback_mana_burn"),
            damage_per_burn_milli: ITEM_DISPERSER.first("damage_per_burn").0,
            affects: Affects::EnemyUnits,
            pierces_immunity: false,
            by_illusions: true,
            ..OnAttack::PLAIN
        }),
        ..from(&ITEM_DISPERSER)
    },
    ItemDef {
        carried: Carried {
            damage: int(&ITEM_ECHO_SABRE, "bonus_damage"),
            attributes: points(Attribute::Strength, int(&ITEM_ECHO_SABRE, "bonus_strength")),
            mana_regen: regen(&ITEM_ECHO_SABRE, "bonus_mana_regen"),
            ..NOTHING
        },
        echo_strike: Some(EchoStrike {
            cooldown_ticks: ITEM_ECHO_SABRE.cooldown.ticks(),
            slow_pct: int(&ITEM_ECHO_SABRE, "movement_slow"),
            // Echo Strike slows movement alone [LOC item_echo_sabre/item_harpoon].
            attack_slow: 0,
            slow_ticks: ticks(&ITEM_ECHO_SABRE, "slow_duration"),
        }),
        ..from(&ITEM_ECHO_SABRE)
    },
    // --- Item Wave C (P4..P9: Mobility, Saves, Spell Shield, Invis & Vision) ---
    ItemDef {
        carried: Carried {
            attributes: points(
                Attribute::Intelligence,
                int(&ITEM_ARCANE_BLINK, "bonus_intellect"),
            ),
            ..NOTHING
        },
        breaks_on_damage: ticks(&ITEM_ARCANE_BLINK, "blink_damage_cooldown"),
        aim: Some(Aim::Point),
        effect: UseSpec::Blink {
            range: int(&ITEM_ARCANE_BLINK, "blink_range"),
            on_land: Some(BlinkLand::Restore {
                heal: int(&ITEM_ARCANE_BLINK, "heal_amount"),
                mana: int(&ITEM_ARCANE_BLINK, "mana_amount"),
            }),
        },
        ..from(&ITEM_ARCANE_BLINK)
    },
    ItemDef {
        carried: Carried {
            attributes: points(Attribute::Agility, int(&ITEM_SWIFT_BLINK, "bonus_agility")),
            ..NOTHING
        },
        breaks_on_damage: ticks(&ITEM_SWIFT_BLINK, "blink_damage_cooldown"),
        aim: Some(Aim::Point),
        effect: UseSpec::Blink {
            range: int(&ITEM_SWIFT_BLINK, "blink_range"),
            on_land: Some(BlinkLand::Swift {
                move_pct: int(&ITEM_SWIFT_BLINK, "bonus_movement"),
                bonus_agi: int(&ITEM_SWIFT_BLINK, "bonus_agi_active"),
                ticks: ticks(&ITEM_SWIFT_BLINK, "duration"),
            }),
        },
        ..from(&ITEM_SWIFT_BLINK)
    },
    ItemDef {
        carried: Carried {
            attributes: points(
                Attribute::Strength,
                int(&ITEM_OVERWHELMING_BLINK, "bonus_strength"),
            ),
            ..NOTHING
        },
        breaks_on_damage: ticks(&ITEM_OVERWHELMING_BLINK, "blink_damage_cooldown"),
        aim: Some(Aim::Point),
        effect: UseSpec::Blink {
            range: int(&ITEM_OVERWHELMING_BLINK, "blink_range"),
            on_land: Some(BlinkLand::Overwhelming {
                radius: int(&ITEM_OVERWHELMING_BLINK, "radius"),
                damage_base: int(&ITEM_OVERWHELMING_BLINK, "damage_base"),
                pct_instant: int(&ITEM_OVERWHELMING_BLINK, "damage_pct_instant"),
                pct_dot: int(&ITEM_OVERWHELMING_BLINK, "damage_pct_over_time"),
                move_slow: int(&ITEM_OVERWHELMING_BLINK, "movement_slow"),
                attack_slow: int(&ITEM_OVERWHELMING_BLINK, "attack_slow"),
                ticks: ticks(&ITEM_OVERWHELMING_BLINK, "duration"),
            }),
        },
        ..from(&ITEM_OVERWHELMING_BLINK)
    },
    ItemDef {
        carried: Carried {
            attributes: points(
                Attribute::Intelligence,
                int(&ITEM_FORCE_STAFF, "bonus_intellect"),
            ),
            hp: int(&ITEM_FORCE_STAFF, "bonus_health"),
            ..NOTHING
        },
        aim: Some(Aim::Unit),
        effect: UseSpec::ForcePush(ForceKind::Force {
            push_length: int(&ITEM_FORCE_STAFF, "push_length"),
            push_ticks: ticks(&ITEM_FORCE_STAFF, "push_time"),
            enemy_range: int(&ITEM_FORCE_STAFF, "enemy_cast_range"),
        }),
        ..from(&ITEM_FORCE_STAFF)
    },
    ItemDef {
        carried: Carried {
            attributes: Attributes {
                strength: Fixed::from_int(int(&ITEM_HURRICANE_PIKE, "bonus_strength")),
                agility: Fixed::from_int(int(&ITEM_HURRICANE_PIKE, "bonus_agility")),
                intelligence: Fixed::from_int(int(&ITEM_HURRICANE_PIKE, "bonus_intellect")),
            },
            hp: int(&ITEM_HURRICANE_PIKE, "bonus_health"),
            ranged_range: int(&ITEM_HURRICANE_PIKE, "base_attack_range"),
            ..NOTHING
        },
        aim: Some(Aim::Unit),
        effect: UseSpec::ForcePush(ForceKind::Pike {
            push_length: int(&ITEM_HURRICANE_PIKE, "push_length"),
            enemy_length: int(&ITEM_HURRICANE_PIKE, "enemy_length"),
            push_ticks: ticks(&ITEM_HURRICANE_PIKE, "push_time"),
            enemy_push_ticks: rules::PIKE_ENEMY_PUSH_TICKS,
            enemy_range: int(&ITEM_HURRICANE_PIKE, "cast_range_enemy"),
            max_attacks: byte(&ITEM_HURRICANE_PIKE, "max_attacks"),
            bonus_attack_speed: int(&ITEM_HURRICANE_PIKE, "bonus_attack_speed"),
            buff_ticks: ticks(&ITEM_HURRICANE_PIKE, "range_duration"),
        }),
        ..from(&ITEM_HURRICANE_PIKE)
    },
    ItemDef {
        carried: Carried {
            attributes: Attributes {
                strength: Fixed::from_int(int(&ITEM_HARPOON, "bonus_strength")),
                agility: Fixed::from_int(int(&ITEM_HARPOON, "bonus_agility")),
                intelligence: Fixed::ZERO,
            },
            damage: int(&ITEM_HARPOON, "bonus_damage"),
            melee_range: int(&ITEM_HARPOON, "base_attack_range_melee"),
            mana_regen: regen(&ITEM_HARPOON, "bonus_mana_regen"),
            ..NOTHING
        },
        aim: Some(Aim::Unit),
        echo_strike: Some(EchoStrike {
            cooldown_ticks: ticks(&ITEM_HARPOON, "passive_cooldown"),
            slow_pct: int(&ITEM_HARPOON, "movement_slow"),
            // Echo Strike slows movement alone [LOC item_echo_sabre/item_harpoon].
            attack_slow: 0,
            slow_ticks: ticks(&ITEM_HARPOON, "slow_duration"),
        }),
        effect: UseSpec::ForcePush(ForceKind::Harpoon {
            pull_ticks: ticks(&ITEM_HARPOON, "pull_duration"),
            pull_distance_pct: int(&ITEM_HARPOON, "pull_distance_pct"),
            min_distance: int(&ITEM_HARPOON, "min_distance"),
            max_distance: int(&ITEM_HARPOON, "max_distance"),
        }),
        ..from(&ITEM_HARPOON)
    },
    ItemDef {
        carried: Carried {
            attributes: Attributes {
                strength: Fixed::from_int(int(&ITEM_CADUCEUS, "bonus_strength")),
                agility: Fixed::from_int(int(&ITEM_CADUCEUS, "bonus_agility")),
                intelligence: Fixed::from_int(int(&ITEM_CADUCEUS, "bonus_intellect")),
            },
            hp: int(&ITEM_CADUCEUS, "bonus_health"),
            hp_regen: regen(&ITEM_CADUCEUS, "bonus_health_regen"),
            mana_regen: regen(&ITEM_CADUCEUS, "bonus_mana_regen"),
            ..NOTHING
        },
        aim: Some(Aim::Unit),
        spell_cast_proc: Some(SpellCastProc {
            enemy_effect: EffectId::CADUCEUS_SLOW,
            enemy_damage: int(&ITEM_CADUCEUS, "bonus_spell_damage"),
            enemy_slow_pct: int(&ITEM_CADUCEUS, "slow"),
            enemy_slow_ticks: ticks(&ITEM_CADUCEUS, "slow_duration"),
            enemy_cooldown: ticks(&ITEM_CADUCEUS, "enemy_proc_cooldown"),
            ally_heal: int(&ITEM_CADUCEUS, "bonus_heal"),
            ally_haste_pct: int(&ITEM_CADUCEUS, "haste"),
            ally_haste_ticks: ticks(&ITEM_CADUCEUS, "haste_duration"),
            ally_cooldown: ticks(&ITEM_CADUCEUS, "ally_proc_cooldown"),
        }),
        effect: UseSpec::ForcePush(ForceKind::Force {
            push_length: int(&ITEM_CADUCEUS, "push_length"),
            push_ticks: ticks(&ITEM_CADUCEUS, "push_time"),
            enemy_range: int(&ITEM_CADUCEUS, "enemy_cast_range"),
        }),
        ..from(&ITEM_CADUCEUS)
    },
    ItemDef {
        carried: Carried {
            attributes: points(
                Attribute::Intelligence,
                int(&ITEM_CYCLONE, "bonus_intellect"),
            ),
            mana_regen: regen(&ITEM_CYCLONE, "bonus_mana_regen"),
            flat_move_speed: int(&ITEM_CYCLONE, "bonus_movement_speed"),
            ..NOTHING
        },
        aim: Some(Aim::Unit),
        effect: UseSpec::Cyclone {
            ticks: ticks(&ITEM_CYCLONE, "cyclone_duration"),
            drop_damage: int(&ITEM_CYCLONE, "tooltip_drop_damage"),
            ally_castable: false,
            movable_speed: 0,
        },
        ..from(&ITEM_CYCLONE)
    },
    ItemDef {
        carried: Carried {
            attributes: points(
                Attribute::Intelligence,
                int(&ITEM_WIND_WAKER, "bonus_intellect"),
            ),
            mana_regen: regen(&ITEM_WIND_WAKER, "bonus_mana_regen"),
            flat_move_speed: int(&ITEM_WIND_WAKER, "bonus_movement_speed"),
            ..NOTHING
        },
        aim: Some(Aim::Unit),
        effect: UseSpec::Cyclone {
            ticks: ticks(&ITEM_WIND_WAKER, "cyclone_duration"),
            drop_damage: int(&ITEM_WIND_WAKER, "tooltip_drop_damage"),
            ally_castable: true,
            movable_speed: int(&ITEM_WIND_WAKER, "tornado_speed"),
        },
        ..from(&ITEM_WIND_WAKER)
    },
    ItemDef {
        carried: Carried {
            attributes: points_with(
                Attribute::Strength,
                int(&ITEM_SPHERE, "bonus_all_stats"),
                int(&ITEM_SPHERE, "bonus_all_stats"),
            ),
            hp_regen: regen(&ITEM_SPHERE, "bonus_health_regen"),
            mana_regen: regen(&ITEM_SPHERE, "bonus_mana_regen"),
            ..NOTHING
        },
        aim: Some(Aim::Unit),
        effect: UseSpec::SpellShield(SpellShieldSpec::Block {
            duration: ticks(&ITEM_SPHERE, "block_cooldown"),
        }),
        ..from(&ITEM_SPHERE)
    },
    ItemDef {
        carried: Carried {
            armor: armor(&ITEM_LOTUS_ORB, "bonus_armor"),
            hp_regen: regen(&ITEM_LOTUS_ORB, "bonus_health_regen"),
            mana_regen: regen(&ITEM_LOTUS_ORB, "bonus_mana_regen"),
            mana: int(&ITEM_LOTUS_ORB, "bonus_mana"),
            ..NOTHING
        },
        aim: Some(Aim::Unit),
        effect: UseSpec::SpellShield(SpellShieldSpec::Reflect {
            duration: ticks(&ITEM_LOTUS_ORB, "active_duration"),
        }),
        ..from(&ITEM_LOTUS_ORB)
    },
    ItemDef {
        aim: Some(Aim::Unit),
        immediate: true,
        ignores_channel: true,
        effect: UseSpec::Invisibility(InvisSpec {
            effect: EffectId::SHADOW_AMULET_FADE,
            fade_ticks: ticks(&ITEM_SHADOW_AMULET, "fade_time"),
            duration: ticks(&ITEM_SHADOW_AMULET, "fade_duration"),
            move_pct: -int(&ITEM_SHADOW_AMULET, "movement_speed_reduction"),
            backstab_damage: 0,
            break_ticks: 0,
            magic_barrier: 0,
            phased: false,
            ally_castable: true,
        }),
        ..from(&ITEM_SHADOW_AMULET)
    },
    ItemDef {
        carried: Carried {
            magic_resist_bp: magic_resist(&ITEM_GLIMMER_CAPE, "bonus_magical_armor"),
            ..NOTHING
        },
        aim: Some(Aim::Unit),
        immediate: true,
        ignores_channel: true,
        effect: UseSpec::Invisibility(InvisSpec {
            effect: EffectId::GLIMMER_CAPE_FADE,
            fade_ticks: ticks(&ITEM_GLIMMER_CAPE, "initial_fade_delay"),
            duration: ticks(&ITEM_GLIMMER_CAPE, "duration"),
            move_pct: int(&ITEM_GLIMMER_CAPE, "active_movement_speed"),
            backstab_damage: 0,
            break_ticks: 0,
            magic_barrier: int(&ITEM_GLIMMER_CAPE, "barrier_block"),
            phased: false,
            ally_castable: true,
        }),
        ..from(&ITEM_GLIMMER_CAPE)
    },
    ItemDef {
        carried: Carried {
            damage: int(&ITEM_INVIS_SWORD, "bonus_damage"),
            attack_speed: int(&ITEM_INVIS_SWORD, "bonus_attack_speed"),
            ..NOTHING
        },
        aim: Some(Aim::Own),
        immediate: true,
        ignores_channel: true,
        effect: UseSpec::Invisibility(InvisSpec {
            effect: EffectId::SHADOW_BLADE_INVIS,
            fade_ticks: ticks(&ITEM_INVIS_SWORD, "windwalk_fade_time"),
            duration: ticks(&ITEM_INVIS_SWORD, "windwalk_duration"),
            move_pct: int(&ITEM_INVIS_SWORD, "windwalk_movement_speed"),
            backstab_damage: int(&ITEM_INVIS_SWORD, "windwalk_bonus_damage"),
            break_ticks: 0,
            magic_barrier: 0,
            phased: true,
            ally_castable: false,
        }),
        ..from(&ITEM_INVIS_SWORD)
    },
    ItemDef {
        carried: Carried {
            damage: int(&ITEM_SILVER_EDGE, "bonus_damage"),
            attack_speed: int(&ITEM_SILVER_EDGE, "bonus_attack_speed"),
            ..NOTHING
        },
        aim: Some(Aim::Own),
        immediate: true,
        ignores_channel: true,
        effect: UseSpec::Invisibility(InvisSpec {
            effect: EffectId::SILVER_EDGE_INVIS,
            fade_ticks: ticks(&ITEM_SILVER_EDGE, "windwalk_fade_time"),
            duration: ticks(&ITEM_SILVER_EDGE, "windwalk_duration"),
            move_pct: int(&ITEM_SILVER_EDGE, "windwalk_movement_speed"),
            backstab_damage: int(&ITEM_SILVER_EDGE, "windwalk_bonus_damage"),
            break_ticks: ticks(&ITEM_SILVER_EDGE, "backstab_duration"),
            magic_barrier: 0,
            phased: true,
            ally_castable: false,
        }),
        ..from(&ITEM_SILVER_EDGE)
    },
    ItemDef {
        aim: Some(Aim::Own),
        spends: Spends::One,
        immediate: true,
        effect: UseSpec::Dust {
            radius: int(&ITEM_DUST, "radius"),
            duration: ticks(&ITEM_DUST, "duration"),
            linger: ticks(&ITEM_DUST, "linger_duration"),
            slow_pct: -int(&ITEM_DUST, "movespeed"),
            damage: int(&ITEM_DUST, "damage"),
        },
        ..from(&ITEM_DUST)
    },
    ItemDef {
        limits: ITEM_GEM.limits,
        public_loot: true,
        aim: Some(Aim::Point),
        passive_true_sight: int(&ITEM_GEM, "radius"),
        drops_on_death: true,
        effect: UseSpec::GemScan {
            active_radius: int(&ITEM_GEM, "active_radius"),
            duration: ticks(&ITEM_GEM, "duration"),
        },
        ..from(&ITEM_GEM)
    },
    ItemDef {
        limits: ITEM_SMOKE_OF_DECEIT.limits,
        aim: Some(Aim::Own),
        spends: Spends::One,
        effect: UseSpec::Smoke {
            radius: int(&ITEM_SMOKE_OF_DECEIT, "application_radius"),
            break_radius: int(&ITEM_SMOKE_OF_DECEIT, "visibility_radius"),
            move_pct: int(&ITEM_SMOKE_OF_DECEIT, "bonus_movement_speed"),
            ticks: ticks(&ITEM_SMOKE_OF_DECEIT, "duration"),
        },
        ..from(&ITEM_SMOKE_OF_DECEIT)
    },
    from(&ITEM_RECIPE_ARCANE_BLINK),
    from(&ITEM_RECIPE_SWIFT_BLINK),
    from(&ITEM_RECIPE_OVERWHELMING_BLINK),
    from(&ITEM_RECIPE_FORCE_STAFF),
    from(&ITEM_RECIPE_HURRICANE_PIKE),
    from(&ITEM_RECIPE_CADUCEUS),
    from(&ITEM_RECIPE_CYCLONE),
    from(&ITEM_RECIPE_WIND_WAKER),
    from(&ITEM_RECIPE_SPHERE),
    from(&ITEM_RECIPE_GLIMMER_CAPE),
    from(&ITEM_RECIPE_SILVER_EDGE),
    from(&ITEM_RECIPE_LOTUS_ORB),
    // Item Wave D: Urn of Shadows, Spirit Vessel, Holy Locket, Phylactery,
    // Bloodslinger, Essence Distiller, Consecrated Wraps (+ their recipes).
    ItemDef {
        carried: Carried {
            attributes: Attributes::all(int(&ITEM_URN_OF_SHADOWS, "bonus_all_stats")),
            armor: armor(&ITEM_URN_OF_SHADOWS, "bonus_armor"),
            mana_regen: regen(&ITEM_URN_OF_SHADOWS, "mana_regen"),
            ..NOTHING
        },
        aim: Some(Aim::Unit),
        spends: Spends::One,
        kept_empty: true,
        death_charge: Some(DeathCharge {
            radius: int(&ITEM_URN_OF_SHADOWS, "soul_radius"),
            initial_charges: byte(&ITEM_URN_OF_SHADOWS, "soul_initial_charge"),
            additional_charges: byte(&ITEM_URN_OF_SHADOWS, "soul_additional_charges"),
            self_death: false,
        }),
        effect: UseSpec::SoulRelease(SoulRelease {
            heal_per_second: int(&ITEM_URN_OF_SHADOWS, "soul_heal_amount"),
            damage_per_second: int(&ITEM_URN_OF_SHADOWS, "soul_damage_amount"),
            current_hp_drain_pct: 0,
            restoration_cut_pct: 0,
            duration_ticks: ticks(&ITEM_URN_OF_SHADOWS, "duration"),
            heal_effect: EffectId::URN_HEAL,
            damage_effect: EffectId::URN_DAMAGE,
            ground_duration_ticks: 0,
            latch_range: 0,
            latch_vision: 0,
            linger_vision_ticks: 0,
            true_sight_and_vision: false,
        }),
        ..from(&ITEM_URN_OF_SHADOWS)
    },
    from(&ITEM_RECIPE_URN_OF_SHADOWS),
    ItemDef {
        carried: Carried {
            attributes: Attributes::all(int(&ITEM_SPIRIT_VESSEL, "bonus_all_stats")),
            armor: armor(&ITEM_SPIRIT_VESSEL, "bonus_armor"),
            mana_regen: regen(&ITEM_SPIRIT_VESSEL, "bonus_mana_regen"),
            ..NOTHING
        },
        aim: Some(Aim::Unit),
        spends: Spends::One,
        kept_empty: true,
        death_charge: Some(DeathCharge {
            radius: int(&ITEM_SPIRIT_VESSEL, "soul_radius"),
            initial_charges: byte(&ITEM_SPIRIT_VESSEL, "soul_initial_charge"),
            additional_charges: byte(&ITEM_SPIRIT_VESSEL, "soul_additional_charges"),
            self_death: true,
        }),
        effect: UseSpec::SoulRelease(SoulRelease {
            heal_per_second: int(&ITEM_SPIRIT_VESSEL, "soul_heal_amount"),
            damage_per_second: int(&ITEM_SPIRIT_VESSEL, "soul_damage_amount"),
            current_hp_drain_pct: byte(&ITEM_SPIRIT_VESSEL, "enemy_hp_drain"),
            restoration_cut_pct: byte(&ITEM_SPIRIT_VESSEL, "restoration_reduction_enemy"),
            duration_ticks: ticks(&ITEM_SPIRIT_VESSEL, "duration"),
            heal_effect: EffectId::SPIRIT_VESSEL_HEAL,
            damage_effect: EffectId::SPIRIT_VESSEL_DAMAGE,
            ground_duration_ticks: 0,
            latch_range: 0,
            latch_vision: 0,
            linger_vision_ticks: 0,
            true_sight_and_vision: false,
        }),
        ..from(&ITEM_SPIRIT_VESSEL)
    },
    from(&ITEM_RECIPE_SPIRIT_VESSEL),
    ItemDef {
        cast_charges: byte(&ITEM_HOLY_LOCKET, "max_charges"),
        cooldown: ticks(&ITEM_HOLY_LOCKET, "use_cooldown"),
        carried: Carried {
            attributes: Attributes::all(int(&ITEM_HOLY_LOCKET, "bonus_all_stats")),
            outgoing_heal_amp_bp: bp(&ITEM_HOLY_LOCKET, "heal_increase_passive"),
            ..NOTHING
        },
        aim: Some(Aim::Unit),
        spends: Spends::All,
        immediate: true,
        kept_empty: true,
        effect: UseSpec::HolyLocket(HolyLocket {
            hp_per_charge: int(&ITEM_HOLY_LOCKET, "health_restore_per_charge"),
            mana_per_charge: int(&ITEM_HOLY_LOCKET, "mana_restore_per_charge"),
            charge_radius: int(&ITEM_HOLY_LOCKET, "charge_radius"),
            active_heal_amp_pct: int(&ITEM_HOLY_LOCKET, "incoming_heal_increase_active"),
            active_buff_ticks: ticks(&ITEM_HOLY_LOCKET, "active_buff_duration"),
            recharge_ticks: ITEM_HOLY_LOCKET.charge_restore_time.ticks(),
        }),
        ..from(&ITEM_HOLY_LOCKET)
    },
    from(&ITEM_RECIPE_HOLY_LOCKET),
    ItemDef {
        carried: Carried {
            attributes: Attributes::all(int(&ITEM_PHYLACTERY, "bonus_all_stats")),
            hp_regen: regen(&ITEM_PHYLACTERY, "bonus_health_regen"),
            mana_regen: regen(&ITEM_PHYLACTERY, "bonus_mana_regen"),
            ..NOTHING
        },
        spell_cast_proc: Some(SpellCastProc {
            enemy_effect: EffectId::PHYLACTERY_SLOW,
            enemy_damage: int(&ITEM_PHYLACTERY, "bonus_spell_damage"),
            enemy_slow_pct: int(&ITEM_PHYLACTERY, "slow"),
            enemy_slow_ticks: ticks(&ITEM_PHYLACTERY, "slow_duration"),
            enemy_cooldown: ITEM_PHYLACTERY.cooldown.ticks(),
            ally_heal: 0,
            ally_haste_pct: 0,
            ally_haste_ticks: 0,
            ally_cooldown: 0,
        }),
        ..from(&ITEM_PHYLACTERY)
    },
    from(&ITEM_RECIPE_PHYLACTERY),
    ItemDef {
        carried: Carried {
            attributes: points(
                Attribute::Intelligence,
                int(&ITEM_BLOODSLINGER, "bonus_intellect"),
            ),
            hp: int(&ITEM_BLOODSLINGER, "bonus_health"),
            mana_regen: regen(&ITEM_BLOODSLINGER, "bonus_mana_regen"),
            ..NOTHING
        },
        aim: Some(Aim::Point),
        spends: Spends::Nothing,
        effect: UseSpec::Bloodslinger(Bloodslinger {
            speed: int(&ITEM_BLOODSLINGER, "speed"),
            radius: int(&ITEM_BLOODSLINGER, "radius"),
            impact_damage: int(&ITEM_BLOODSLINGER, "impact_damage"),
            damage_per_second: int(&ITEM_BLOODSLINGER, "damage_over_time"),
            slow_min_pct: -int(&ITEM_BLOODSLINGER, "movespeed_slow_min"),
            slow_max_pct: -int(&ITEM_BLOODSLINGER, "movespeed_slow_max"),
            debuff_ticks: ticks(&ITEM_BLOODSLINGER, "debuff_duration"),
        }),
        ..from(&ITEM_BLOODSLINGER)
    },
    from(&ITEM_RECIPE_BLOODSLINGER),
    ItemDef {
        carried: Carried {
            attributes: Attributes::all(int(&ITEM_ESSENCE_DISTILLER, "bonus_all_stats")),
            armor: armor(&ITEM_ESSENCE_DISTILLER, "bonus_armor"),
            mana: int(&ITEM_ESSENCE_DISTILLER, "bonus_mana"),
            mana_regen: regen(&ITEM_ESSENCE_DISTILLER, "mana_regen"),
            ..NOTHING
        },
        aim: Some(Aim::Point),
        spends: Spends::One,
        kept_empty: true,
        death_charge: Some(DeathCharge {
            radius: int(&ITEM_ESSENCE_DISTILLER, "soul_radius"),
            initial_charges: byte(&ITEM_ESSENCE_DISTILLER, "soul_initial_charge"),
            additional_charges: byte(&ITEM_ESSENCE_DISTILLER, "soul_additional_charges"),
            self_death: false,
        }),
        effect: UseSpec::SoulRelease(SoulRelease {
            heal_per_second: int(&ITEM_ESSENCE_DISTILLER, "soul_heal_amount"),
            damage_per_second: int(&ITEM_ESSENCE_DISTILLER, "soul_damage_amount"),
            current_hp_drain_pct: 0,
            restoration_cut_pct: 0,
            duration_ticks: ticks(&ITEM_ESSENCE_DISTILLER, "duration"),
            heal_effect: EffectId::ESSENCE_DISTILLER_HEAL,
            damage_effect: EffectId::ESSENCE_DISTILLER_DAMAGE,
            ground_duration_ticks: ticks(&ITEM_ESSENCE_DISTILLER, "ground_duration"),
            latch_range: int(&ITEM_ESSENCE_DISTILLER, "latch_range"),
            latch_vision: int(&ITEM_ESSENCE_DISTILLER, "latch_vision"),
            linger_vision_ticks: ticks(&ITEM_ESSENCE_DISTILLER, "linger_after_latch_duration"),
            true_sight_and_vision: true,
        }),
        ..from(&ITEM_ESSENCE_DISTILLER)
    },
    from(&ITEM_RECIPE_ESSENCE_DISTILLER),
    ItemDef {
        carried: Carried {
            attributes: Attributes::all(int(&ITEM_CONSECRATED_WRAPS, "bonus_all_stats")),
            hp: int(&ITEM_CONSECRATED_WRAPS, "bonus_health"),
            magic_resist_bp: magic_resist(&ITEM_CONSECRATED_WRAPS, "bonus_spell_resist"),
            ..NOTHING
        },
        kept_empty: true,
        charge_barrier: Some(ChargeBarrier {
            max_charges: ITEM_CONSECRATED_WRAPS.max_charges,
            recharge_ticks: ITEM_CONSECRATED_WRAPS.charge_restore_time.ticks(),
            barrier_per_stack: int(&ITEM_CONSECRATED_WRAPS, "barrier_per_stack"),
            max_barrier: int(&ITEM_CONSECRATED_WRAPS, "max_barrier_tooltip"),
            duration_ticks: ticks(&ITEM_CONSECRATED_WRAPS, "duration"),
            move_speed_pct: byte(&ITEM_CONSECRATED_WRAPS, "movement_speed_pct_on_stack_gain"),
        }),
        ..from(&ITEM_CONSECRATED_WRAPS)
    },
    from(&ITEM_RECIPE_CONSECRATED_WRAPS),
    ItemDef {
        aim: Some(Aim::Own),
        carried: Carried {
            attributes: Attributes {
                strength: Fixed::from_int(int(&ITEM_MANTA, "bonus_strength")),
                agility: Fixed::from_int(int(&ITEM_MANTA, "bonus_agility")),
                intelligence: Fixed::from_int(int(&ITEM_MANTA, "bonus_intellect")),
            },
            attack_speed: int(&ITEM_MANTA, "bonus_attack_speed"),
            move_speed_pct: int(&ITEM_MANTA, "bonus_movement_speed"),
            ..NOTHING
        },
        effect: UseSpec::Manta,
        ..from(&ITEM_MANTA)
    },
    ItemDef {
        aim: Some(Aim::Own),
        immediate: true,
        ignores_channel: true,
        cooldown: ticks(&ITEM_ARMLET, "toggle_cooldown"),
        carried: Carried {
            damage: int(&ITEM_ARMLET, "bonus_damage"),
            attack_speed: int(&ITEM_ARMLET, "bonus_attack_speed"),
            armor: armor(&ITEM_ARMLET, "bonus_armor"),
            hp_regen: regen(&ITEM_ARMLET, "bonus_health_regen"),
            ..NOTHING
        },
        effect: UseSpec::UnholyToggle,
        ..from(&ITEM_ARMLET)
    },
    ItemDef {
        aim: Some(Aim::Own),
        immediate: true,
        ignores_channel: true,
        cooldown: ticks(&ITEM_BERSERKERS_SABATONS, "toggle_cooldown"),
        carried: berserkers_sabatons("bonus_movement_speed_melee"),
        ranged: Some(berserkers_sabatons("bonus_movement_speed_ranged")),
        effect: UseSpec::UnholyToggle,
        ..from(&ITEM_BERSERKERS_SABATONS)
    },
    ItemDef {
        carried: Carried {
            hp: int(&ITEM_AEON_DISK, "bonus_health"),
            mana: int(&ITEM_AEON_DISK, "bonus_mana"),
            ..NOTHING
        },
        ..from(&ITEM_AEON_DISK)
    },
    ItemDef {
        aim: Some(Aim::Unit),
        spends: Spends::One,
        kept_empty: true,
        carried: Carried {
            attack_speed: int(&ITEM_HAND_OF_MIDAS, "bonus_attack_speed"),
            ..NOTHING
        },
        effect: UseSpec::Transmute,
        ..from(&ITEM_HAND_OF_MIDAS)
    },
    ItemDef {
        aim: Some(Aim::Unit),
        carried: Carried {
            attributes: Attributes::all(int(&ITEM_HELM_OF_THE_DOMINATOR, "bonus_stats")),
            armor: armor(&ITEM_HELM_OF_THE_DOMINATOR, "bonus_armor"),
            hp_regen: regen(&ITEM_HELM_OF_THE_DOMINATOR, "bonus_regen"),
            ..NOTHING
        },
        effect: UseSpec::Dominate { overlord: false },
        ..from(&ITEM_HELM_OF_THE_DOMINATOR)
    },
    ItemDef {
        aim: Some(Aim::Unit),
        carried: Carried {
            attributes: Attributes::all(int(&ITEM_HELM_OF_THE_OVERLORD, "bonus_stats")),
            armor: armor(&ITEM_HELM_OF_THE_OVERLORD, "bonus_armor"),
            hp_regen: regen(&ITEM_HELM_OF_THE_OVERLORD, "bonus_regen"),
            ..NOTHING
        },
        effect: UseSpec::Dominate { overlord: true },
        ..from(&ITEM_HELM_OF_THE_OVERLORD)
    },
    carried(
        &ITEM_TRAVEL_BOOTS,
        Carried {
            move_speed: int(&ITEM_TRAVEL_BOOTS, "bonus_movement_speed"),
            ..NOTHING
        },
    ),
    carried(
        &ITEM_TRAVEL_BOOTS_2,
        Carried {
            move_speed: int(&ITEM_TRAVEL_BOOTS_2, "bonus_movement_speed"),
            ..NOTHING
        },
    ),
    ItemDef {
        aim: Some(Aim::Point),
        carried: Carried {
            attributes: Attributes {
                strength: Fixed::from_int(int(&ITEM_METEOR_HAMMER, "bonus_strength")),
                agility: Fixed::from_int(int(&ITEM_METEOR_HAMMER, "bonus_agility")),
                intelligence: Fixed::from_int(int(&ITEM_METEOR_HAMMER, "bonus_intellect")),
            },
            spell_amp_pct: int(&ITEM_METEOR_HAMMER, "spell_amp"),
            mana_regen_amp_pct: int(&ITEM_METEOR_HAMMER, "mana_regen_multiplier"),
            ..NOTHING
        },
        effect: UseSpec::Meteor {
            radius: int(&ITEM_METEOR_HAMMER, "impact_radius"),
            impact_hp_pct: 0,
        },
        ..from(&ITEM_METEOR_HAMMER)
    },
    ItemDef {
        aim: Some(Aim::Point),
        carried: Carried {
            attributes: Attributes {
                strength: Fixed::from_int(int(&ITEM_STARFORGE, "bonus_strength")),
                agility: Fixed::from_int(int(&ITEM_STARFORGE, "bonus_agility")),
                intelligence: Fixed::from_int(int(&ITEM_STARFORGE, "bonus_intellect")),
            },
            spell_amp_pct: int(&ITEM_STARFORGE, "spell_amp"),
            mana_regen_amp_pct: int(&ITEM_STARFORGE, "mana_regen_multiplier"),
            ..NOTHING
        },
        effect: UseSpec::Meteor {
            radius: int(&ITEM_STARFORGE, "impact_radius"),
            impact_hp_pct: int(&ITEM_STARFORGE, "impact_damage_units_pct_health"),
        },
        ..from(&ITEM_STARFORGE)
    },
    ItemDef {
        aim: Some(Aim::Unit),
        carried: Carried {
            damage: int(&ITEM_MJOLLNIR, "bonus_damage"),
            attack_speed: int(&ITEM_MJOLLNIR, "bonus_attack_speed"),
            strikes: &[MJOLLNIR_CHAIN],
            ..NOTHING
        },
        effect: UseSpec::StaticCharge,
        ..from(&ITEM_MJOLLNIR)
    },
    ItemDef {
        aim: Some(Aim::Own),
        immediate: true,
        limits: ITEM_RAPIER.limits,
        carried_levels: &[RAPIER_ATTACK, RAPIER_SPELL],
        effect: UseSpec::RapierToggle,
        pickup: crate::PickupEligibility::RealHero,
        public_loot: true,
        ..from(&ITEM_RAPIER)
    },
    from(&ITEM_RECIPE_MANTA),
    from(&ITEM_RECIPE_ARMLET),
    from(&ITEM_RECIPE_BERSERKERS_SABATONS),
    from(&ITEM_RECIPE_AEON_DISK),
    from(&ITEM_RECIPE_HAND_OF_MIDAS),
    from(&ITEM_RECIPE_HELM_OF_THE_DOMINATOR),
    from(&ITEM_RECIPE_HELM_OF_THE_OVERLORD),
    from(&ITEM_RECIPE_TRAVEL_BOOTS),
    from(&ITEM_RECIPE_METEOR_HAMMER),
    from(&ITEM_RECIPE_STARFORGE),
    from(&ITEM_RECIPE_MJOLLNIR),
    ItemDef {
        aim: Some(Aim::Own),
        spends: Spends::One,
        immediate: true,
        limits: ITEM_HORN_OF_BATTLE_GREATER.limits,
        effect: UseSpec::GreaterHorn {
            mega_waves: byte(&ITEM_HORN_OF_BATTLE_GREATER, "mega_waves"),
        },
        ..from(&ITEM_HORN_OF_BATTLE_GREATER)
    },
];

const fn berserkers_sabatons(move_speed_key: &str) -> Carried {
    let d = &ITEM_BERSERKERS_SABATONS;
    Carried {
        move_speed: int(d, move_speed_key),
        damage: int(d, "bonus_damage"),
        attack_speed: int(d, "bonus_attack_speed"),
        armor: armor(d, "bonus_armor"),
        hp_regen: regen(d, "bonus_health_regen"),
        ..NOTHING
    }
}

const MJOLLNIR_CHAIN: Strike = Strike::Chain {
    chance_pct: int(&ITEM_MJOLLNIR, "chain_chance"),
    damage: int(&ITEM_MJOLLNIR, "chain_damage"),
    strikes: byte(&ITEM_MJOLLNIR, "chain_strikes"),
    radius: int(&ITEM_MJOLLNIR, "chain_radius"),
    delay_ms: ITEM_MJOLLNIR.first("chain_delay").0,
    wait_ms: ITEM_MJOLLNIR.first("chain_cooldown").0,
};

const RAPIER_ATTACK: Carried = Carried {
    damage: int(&ITEM_RAPIER, "bonus_damage"),
    ..NOTHING
};

const RAPIER_SPELL: Carried = Carried {
    damage: int(&ITEM_RAPIER, "bonus_damage_base"),
    spell_amp_pct: int(&ITEM_RAPIER, "bonus_spell_amp"),
    ..NOTHING
};

const fn quickened_level(l: usize) -> Carried {
    Carried {
        flat_move_speed: int_at(&ITEM_ENHANCEMENT_QUICKENED, "movement_speed", l),
        mana: int_at(&ITEM_ENHANCEMENT_QUICKENED, "max_mana", l),
        evasion: odds_at(&ITEM_ENHANCEMENT_QUICKENED, "evasion", l),
        ..NOTHING
    }
}

const fn vital_level(l: usize) -> Carried {
    Carried {
        hp_regen: regen_at(&ITEM_ENHANCEMENT_VITAL, "health_regen", l),
        mana_regen: regen_at(&ITEM_ENHANCEMENT_VITAL, "mana_regen", l),
        ..NOTHING
    }
}

const fn brawny_level(l: usize) -> Carried {
    Carried {
        hp: int_at(&ITEM_ENHANCEMENT_BRAWNY, "health_bonus", l),
        hp_regen: regen_at(&ITEM_ENHANCEMENT_BRAWNY, "health_regen", l),
        lifesteal_pct: int_at(&ITEM_ENHANCEMENT_BRAWNY, "lifesteal", l),
        ..NOTHING
    }
}

const fn tough_level(l: usize) -> Carried {
    Carried {
        damage: int_at(&ITEM_ENHANCEMENT_TOUGH, "bonus_damage", l),
        armor: armor_at(&ITEM_ENHANCEMENT_TOUGH, "armor", l),
        knockback_resist_bp: bp_at(&ITEM_ENHANCEMENT_TOUGH, "knockback_resist", l),
        ..NOTHING
    }
}

const fn alert_level(l: usize) -> Carried {
    Carried {
        attack_speed: int_at(&ITEM_ENHANCEMENT_ALERT, "bonus_attack_speed", l),
        night_vision: int_at(&ITEM_ENHANCEMENT_ALERT, "bonus_night_vision", l),
        ranged_range: int_at(&ITEM_ENHANCEMENT_ALERT, "bonus_attack_range", l),
        melee_range: int_at(&ITEM_ENHANCEMENT_ALERT, "bonus_attack_range_melee", l),
        ..NOTHING
    }
}

const fn mystical_level(l: usize) -> Carried {
    Carried {
        mana_regen: regen_at(&ITEM_ENHANCEMENT_MYSTICAL, "mana_regen", l),
        magic_resist_bp: bp_at(&ITEM_ENHANCEMENT_MYSTICAL, "magic_res", l),
        mana_cost_cut_bp: bp_at(&ITEM_ENHANCEMENT_MYSTICAL, "manacost_reduction", l),
        ..NOTHING
    }
}

const fn crude_level(l: usize) -> Carried {
    Carried {
        restoration_amp_bp: bp_at(&ITEM_ENHANCEMENT_CRUDE, "health_restoration", l),
        bat_reduce_pct: int_at(&ITEM_ENHANCEMENT_CRUDE, "bat_reduce", l),
        intelligence_pct: int_at(&ITEM_ENHANCEMENT_CRUDE, "intelligence_pct", l),
        ..NOTHING
    }
}

const fn nimble_level(l: usize) -> Carried {
    Carried {
        move_speed_pct: int_at(&ITEM_ENHANCEMENT_NIMBLE, "movespeed_pct", l),
        damage: int_at(&ITEM_ENHANCEMENT_NIMBLE, "bonus_damage", l),
        hp_regen: neg_regen_at(&ITEM_ENHANCEMENT_NIMBLE, "hp_regen_reduce", l),
        ..NOTHING
    }
}

const fn keen_eyed_level(l: usize) -> Carried {
    Carried {
        cast_range_bonus: int_at(&ITEM_ENHANCEMENT_KEEN_EYED, "cast_range_bonus", l),
        mana_regen: regen_at(&ITEM_ENHANCEMENT_KEEN_EYED, "bonus_mana_regen", l),
        mana_pct: -int_at(&ITEM_ENHANCEMENT_KEEN_EYED, "mana_reduction_pct", l),
        ..NOTHING
    }
}

const fn titanic_level(l: usize) -> Carried {
    Carried {
        base_damage_pct: int_at(&ITEM_ENHANCEMENT_TITANIC, "base_attack_damage", l),
        status_resist_bp: bp_at(&ITEM_ENHANCEMENT_TITANIC, "status_resistance", l),
        attack_speed: int_at(&ITEM_ENHANCEMENT_TITANIC, "attack_speed", l),
        ..NOTHING
    }
}

/// A critical strike of an item: `crit_chance` percent to deal `crit_multiplier` percent, or that
/// percent on top as magic, never on a building.
const fn crit(d: &ItemData, magic: bool) -> Strike {
    Strike::Crit {
        chance_pct: int(d, "crit_chance"),
        mult_pct: [int(d, "crit_multiplier"); 4],
        magic,
        targets: ProcTargets::EnemyUnits,
    }
}

const CRYSTALYS_CRIT: Strike = crit(&ITEM_LESSER_CRIT, false);
const DAEDALUS_CRIT: Strike = crit(&ITEM_GREATER_CRIT, false);
const PHANTOM_CRIT: Strike = crit(&ITEM_REVENANTS_BROOCH, true);
const IMP_CLAW_CRIT: Strike = Strike::Crit {
    chance_pct: 100,
    mult_pct: [int(&ITEM_IMP_CLAW, "crit_multiplier"); 4],
    magic: false,
    targets: ProcTargets::EnemyUnits,
};

/// Health regeneration, in hundredths a second, 7.41f's Guardian Greaves gave a wearer below a
/// quarter of its health (`aura_health_regen_bonus` 14.5), gone from 7.42's script.
const GREAVES_741_LOW_HEALTH_REGEN_HUNDREDTHS: i32 = 1450;

/// A bash of an item, at the chance of `chance_key`: `bonus_chance_damage` physical damage
/// riding with the attack and a stun of `bash_duration`, Dota's `modifier_bashed`.
const fn bash(d: &ItemData, chance_key: &str) -> Strike {
    Strike::Bash {
        chance_pct: int(d, chance_key),
        damage: [int(d, "bonus_chance_damage"); 4],
        stun_ms: [d.first("bash_duration").0; 4],
        effect: EffectId::BASHED,
        rolls_at: ProcTargets::Any,
        lands_on: ProcTargets::Units,
    }
}

/// What a Skull Basher carries besides its bash.
const BASHER: Carried = Carried {
    attributes: points(Attribute::Strength, int(&ITEM_BASHER, "bonus_strength")),
    damage: int(&ITEM_BASHER, "bonus_damage"),
    ..NOTHING
};

/// What a Battle Fury carries besides its Quell and Cleave.
const BFURY: Carried = Carried {
    damage: int(&ITEM_BFURY, "bonus_damage"),
    hp_regen: regen(&ITEM_BFURY, "bonus_health_regen"),
    mana_regen: regen(&ITEM_BFURY, "bonus_mana_regen"),
    ..NOTHING
};

// Dota's script names the cleave's radii (7.00, Cleave Mechanics: starting and ending radius)
// `cleave_starting_width` and `cleave_ending_width`.
const BFURY_CLEAVE: Strike = Strike::Cleave {
    hero_pct: int(&ITEM_BFURY, "cleave_damage_percent"),
    creep_pct: int(&ITEM_BFURY, "cleave_damage_percent_creep"),
    start_radius: int(&ITEM_BFURY, "cleave_starting_width"),
    end_radius: int(&ITEM_BFURY, "cleave_ending_width"),
    distance: int(&ITEM_BFURY, "cleave_distance"),
};

const MAELSTROM_CHAIN: Strike = Strike::Chain {
    chance_pct: int(&ITEM_MAELSTROM, "chain_chance"),
    damage: int(&ITEM_MAELSTROM, "chain_damage"),
    strikes: byte(&ITEM_MAELSTROM, "chain_strikes"),
    radius: int(&ITEM_MAELSTROM, "chain_radius"),
    delay_ms: ITEM_MAELSTROM.first("chain_delay").0,
    wait_ms: ITEM_MAELSTROM.first("chain_cooldown").0,
};

/// What a Specialist's Array carries besides its Splitshot.
const SPECIALISTS_ARRAY: Carried = Carried {
    attributes: points(Attribute::Agility, int(&ITEM_SPECIALISTS_ARRAY, "agility")),
    damage: int(&ITEM_SPECIALISTS_ARRAY, "damage"),
    ..NOTHING
};

const SPLITSHOT: Strike = Strike::Split {
    chance_pct: int(&ITEM_SPECIALISTS_ARRAY, "proc_chance"),
    count: byte(&ITEM_SPECIALISTS_ARRAY, "count"),
    range_bonus: int(&ITEM_SPECIALISTS_ARRAY, "secondary_target_range_bonus"),
    angle: int(&ITEM_SPECIALISTS_ARRAY, "secondary_target_angle"),
    base_damage: int(&ITEM_SPECIALISTS_ARRAY, "base_proc_dmg"),
    pct: int(&ITEM_SPECIALISTS_ARRAY, "proc_dmg_pct"),
};

/// A damage block of an item: `block_chance` percent to block `amount_key`.
const fn block(d: &ItemData, amount_key: &str) -> DamageBlock {
    DamageBlock {
        chance: odds(d, "block_chance"),
        amount: int(d, amount_key),
    }
}

/// What a Vanguard carries besides its damage block.
const VANGUARD: Carried = Carried {
    hp: int(&ITEM_VANGUARD, "bonus_health"),
    hp_regen: regen(&ITEM_VANGUARD, "bonus_health_regen"),
    ..NOTHING
};

/// What a Crimson Guard carries besides its damage block.
const CRIMSON_GUARD: Carried = Carried {
    hp: int(&ITEM_CRIMSON_GUARD, "bonus_health"),
    hp_regen: regen(&ITEM_CRIMSON_GUARD, "bonus_health_regen"),
    armor: armor(&ITEM_CRIMSON_GUARD, "bonus_armor"),
    ..NOTHING
};

/// What an Abyssal Blade carries besides its bash.
const ABYSSAL_BLADE: Carried = Carried {
    damage: int(&ITEM_ABYSSAL_BLADE, "bonus_damage"),
    attributes: Attributes {
        strength: Fixed::from_int(int(&ITEM_ABYSSAL_BLADE, "bonus_strength")),
        agility: Fixed::from_int(int(&ITEM_ABYSSAL_BLADE, "bonus_agility")),
        intelligence: Fixed::ZERO,
    },
    melee_range: int(&ITEM_ABYSSAL_BLADE, "base_attack_range_melee"),
    ..NOTHING
};

const fn dagon(d: &ItemData, level: usize) -> ItemDef {
    ItemDef {
        carried: Carried {
            attributes: Attributes::all(int_at(d, "bonus_all_stats", level)),
            hp: int_at(d, "bonus_health", level),
            mana: int_at(d, "bonus_mana", level),
            cast_range_bonus: int_at(d, "cast_range_bonus", level),
            ..NOTHING
        },
        aim: Some(Aim::Unit),
        effect: UseSpec::TargetNuke {
            damage: int_at(d, "damage", level),
            kind: DamageKind::Magical,
            kills_illusions: true,
            // Dota 7.42 removed Dagon's innate spell lifesteal.
            heal_pct: 0,
        },
        ..from(d)
    }
}

const HYDRAS_BREATH: Carried = Carried {
    attributes: Attributes {
        strength: Fixed::from_int(int(&ITEM_HYDRAS_BREATH, "strength")),
        agility: Fixed::from_int(int(&ITEM_HYDRAS_BREATH, "agility")),
        intelligence: Fixed::ZERO,
    },
    damage: int(&ITEM_HYDRAS_BREATH, "damage"),
    ranged_range: int(&ITEM_HYDRAS_BREATH, "base_attack_range"),
    ..NOTHING
};

const HYDRAS_SPLITSHOT: Strike = Strike::Split {
    chance_pct: int(&ITEM_HYDRAS_BREATH, "proc_chance"),
    count: byte(&ITEM_HYDRAS_BREATH, "count"),
    range_bonus: int(&ITEM_HYDRAS_BREATH, "secondary_target_range_bonus"),
    angle: int(&ITEM_HYDRAS_BREATH, "secondary_target_angle"),
    base_damage: int(&ITEM_HYDRAS_BREATH, "base_proc_dmg"),
    pct: int(&ITEM_HYDRAS_BREATH, "proc_dmg_pct"),
};

// The numbers the attack procs read that the script says twice or leaves to their rows.
const _: () = {
    // Skull Basher's bash waits the item's cooldown, which is its `bash_cooldown`.
    assert!(ITEM_BASHER.cooldown.0 as i32 == ITEM_BASHER.first("bash_cooldown").0);
    // Specialist's Array's primary attack deals all of a plain swing ("The primary attack deals
    // 20 + 100% damage of a normal attack"), its `base_proc_dmg` on top.
    assert!(int(&ITEM_SPECIALISTS_ARRAY, "proc_dmg_pct_primary_tooltip") == 100);
    // It carries no attribute but agility: its `all_stats` is nothing.
    assert!(int(&ITEM_SPECIALISTS_ARRAY, "all_stats") == 0);
    // Chain Lightning deals as much to an illusion as to anything else (Dota 7.39d: "Chain
    // Lightning no longer deals bonus damage to illusions").
    assert!(int(&ITEM_MAELSTROM, "illusion_multiplier_pct") == 100);
    // Battle Fury's cleave widths widen with an AoE bonus and its reach does not.
    assert!(ITEM_BFURY.widened("cleave_starting_width"));
    assert!(ITEM_BFURY.widened("cleave_ending_width"));
    assert!(!ITEM_BFURY.widened("cleave_distance"));
};

/// What Sange and Yasha carries, its movement speed of the key a melee or a ranged carrier
/// reads.
const fn sange_and_yasha(move_speed_key: &str) -> Carried {
    let d = &ITEM_SANGE_AND_YASHA;
    Carried {
        attributes: Attributes {
            strength: Fixed::from_int(int(d, "bonus_strength")),
            agility: Fixed::from_int(int(d, "bonus_agility")),
            intelligence: Fixed::ZERO,
        },
        attack_speed: int(d, "bonus_attack_speed"),
        move_speed_pct: int(d, move_speed_key),
        status_resist_bp: bp(d, "status_resistance"),
        slow_resist_bp: bp(d, "slow_resistance"),
        restoration_amp_bp: bp(d, "hp_regen_amp"),
        ..NOTHING
    }
}

/// What Yasha and Kaya carries, its movement speed of the key a melee or a ranged carrier reads.
const fn yasha_and_kaya(move_speed_key: &str) -> Carried {
    let d = &ITEM_YASHA_AND_KAYA;
    Carried {
        attributes: Attributes {
            strength: Fixed::ZERO,
            agility: Fixed::from_int(int(d, "bonus_agility")),
            intelligence: Fixed::from_int(int(d, "bonus_intellect")),
        },
        attack_speed: int(d, "bonus_attack_speed"),
        move_speed_pct: int(d, move_speed_key),
        spell_amp_pct: int(d, "spell_amp"),
        mana_regen_amp_pct: int(d, "mana_regen_multiplier"),
        cast_speed_pct: int(d, "cast_speed_pct"),
        ..NOTHING
    }
}

/// One kind of lotus, as its script gives it.
const fn lotus(d: &ItemData) -> ItemDef {
    ItemDef {
        aim: Some(Aim::Own),
        spends: Spends::One,
        immediate: true,
        ally: Some(AllyUse::Effect { percent: 100 }),
        shared_wait: true,
        take_range: LOTUS_TAKE_RANGE,
        components: &[],
        charge_recipes: d.builds,
        effect: UseSpec::Eat {
            health: int(d, "replenish_amount"),
            mana: int(d, "replenish_amount"),
        },
        ..from(d)
    }
}

// The server beats a grenade's debuff once a second and reads a scroll's band
// as a ring around a building: the script must say the same.
const _: () = {
    assert!(ITEM_BLOOD_GRENADE.first("tick_rate").0 == 1000);
    assert!(ITEM_BLOOD_GRENADE.first("movespeed_slow").0 < 0);
    assert!(ITEM_BLOOD_GRENADE.cast_range > int(&ITEM_BLOOD_GRENADE, "radius"));
    let (near, far) = (
        int(&ITEM_TPSCROLL, "minimum_distance"),
        int(&ITEM_TPSCROLL, "maximum_distance"),
    );
    assert!(near < far);
    assert!(rules::SCROLL_LANDING_RINGS * rules::SCROLL_LANDING_STEP < far);
    assert!(ITEM_TPSCROLL.channel.ticks() < ITEM_TPSCROLL.cooldown.ticks());
};

// What an attack lays is taken off as the item's `SpellDispellableType` says: the effect's row
// agrees with the script.
const _: () = {
    assert!(matches!(ITEM_BLIGHT_STONE.dispel, Dispel::Basic));
    assert!(crate::EFFECTS[EffectId::CORRUPTION.0 as usize].dispellable);
    assert!(ITEM_BLIGHT_STONE.first("corruption_armor").0 < 0);
    assert!(matches!(ITEM_ORB_OF_VENOM.dispel, Dispel::Basic));
    assert!(crate::EFFECTS[EffectId::POISON_ATTACK.0 as usize].dispellable);
    // Frost names no SpellDispellableType; Liquipedia, Orb of Frost: its debuff is "Dispellable by
    // any Dispel sources".
    assert!(matches!(ITEM_ORB_OF_FROST.dispel, Dispel::Unstated));
    assert!(crate::EFFECTS[EffectId::FROST.0 as usize].dispellable);
    assert!(ITEM_ORB_OF_FROST.first("slow_melee").0 < 0);
    assert!(ITEM_ORB_OF_FROST.first("slow_ranged").0 < 0);
    // A beat is a whole number of ticks, and removes a whole share of the damage per second.
    assert!(ticks(&ITEM_ORB_OF_VENOM, "tick_interval") > 0);
    assert!(
        ticks(&ITEM_ORB_OF_VENOM, "tick_interval") as i64 * 1000
            == ITEM_ORB_OF_VENOM.first("tick_interval").0 as i64 * rules::TICKS_PER_SECOND as i64
    );
    assert!(
        (int(&ITEM_ORB_OF_VENOM, "damage") * ticks(&ITEM_ORB_OF_VENOM, "tick_interval") as i32)
            % rules::TICKS_PER_SECOND as i32
            == 0
    );
};

// The radii of the catalogue an AoE bonus widens are the ones the script marks: a value that
// ever stops being marked fails the build here (`affected_by_aoe_increase`).
const _: () = {
    assert!(ITEM_MAGIC_STICK.widened("charge_radius"));
    assert!(ITEM_MAGIC_WAND.widened("charge_radius"));
    assert!(ITEM_HOLY_LOCKET.widened("charge_radius"));
    assert!(ITEM_BLOOD_GRENADE.widened("radius"));
    assert!(ITEM_BLOODSLINGER.widened("radius"));
    assert!(ITEM_URN_OF_SHADOWS.widened("soul_radius"));
    assert!(ITEM_SPIRIT_VESSEL.widened("soul_radius"));
    assert!(ITEM_ESSENCE_DISTILLER.widened("soul_radius"));
    assert!(ITEM_BLOODSLINGER.first("tick_rate").0 == 1000);
    assert!(ITEM_BLOODSLINGER.first("movespeed_slow_min").0 < 0);
    assert!(ITEM_BLOODSLINGER.first("movespeed_slow_max").0 < 0);
    assert!(
        ITEM_BLOODSLINGER.first("movespeed_slow_max").0
            <= ITEM_BLOODSLINGER.first("movespeed_slow_min").0
    );
};

// Ghost Form is taken off by a basic dispel, as `SpellDispellableType` says.
const _: () = {
    assert!(matches!(ITEM_GHOST.dispel, Dispel::Basic));
    assert!(crate::EFFECTS[EffectId::GHOST_FORM.0 as usize].dispellable);
    assert!(ITEM_GHOST.first("extra_spell_damage_percent").0 < 0);
};

// Infused Raindrops is bought with as many charges as its blocks: the script says both.
const _: () =
    assert!(ITEM_INFUSED_RAINDROP.charges as i32 == int(&ITEM_INFUSED_RAINDROP, "initial_charges"));

// A Bottle is bought full: the charges it is bought with are all it holds, and the server fills
// one to them.
const _: () = assert!(ITEM_BOTTLE.charges as i32 == int(&ITEM_BOTTLE, "max_charges"));

const _: () = {
    let mut index = 0;
    while index < ITEM_ROWS.len() {
        if let UseSpec::Ward { units, .. } = ITEM_ROWS[index].effect {
            assert!(!units.is_empty());
        }
        index += 1;
    }
};

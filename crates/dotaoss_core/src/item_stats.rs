//! What the effects items lay do to the stats of their wearer: the tables of the effects an item
//! lays with a stat change. Each reads the numbers of the item's row ([`crate::ItemDef`]) at the
//! item's level.

use dotaoss_proto::{Attribute, Fixed, ItemId};

use crate::effect_stat::effect_forms;
use crate::{
    BlinkLand, EffectStat, Laying, StatDelta, UNHOLY_RAMP_TICKS, UseSpec, percent_to_bp,
    unholy_strength_bonus_armor,
};

effect_forms! {
    /// Who wears the speed of Phase Boots' active or of Berserker's Sabatons: a hero that fights
    /// up close or from afar, each with a speed of its own.
    PhaseBootsForm { Melee, Ranged }
}

/// The attack speed of the swing Echo Sabre's strike gives its wearer: a number of DotaOSS's own.
/// Dota gives it on its generic `modifier_temp_attack_speed_boosted`, and the number is in its
/// code alone: the item's script holds none, no tooltip names it, and the `attack_speed` the
/// modifier's entry in a real replay carries is zero. To settle it, time the two strikes of a
/// wearer in live Dota 7.42a and compare.
const ECHO_STRIKE_ATTACK_SPEED: i16 = 490;

/// Echo Sabre's strike: the wearer's follow-up swing comes quickly.
pub fn echo_sabre_haste(_laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        attack_speed: ECHO_STRIKE_ATTACK_SPEED,
        ..StatDelta::ZERO
    })
}

/// A Forager's Stats a hero has eaten: points of its primary attribute, or a share of each
/// attribute for a hero without one. The wearer's primary attribute is the laying's.
pub fn foragers_stats(laying: &Laying<'_>) -> EffectStat {
    let stats = laying
        .item(ItemId::FORAGERS_STATS)
        .foraged_stats
        .expect("Forager's Stats gives stats");
    let level = laying.item_level();
    let primary = (stats.primary.at(level).trunc() * 10) as i16;
    let universal = (stats.universal.at(level).0 / 100) as i16;
    let (str_tenths, agi_tenths, int_tenths) = match laying.wearer_attributes.1 {
        Some(Attribute::Strength) => (primary, 0, 0),
        Some(Attribute::Agility) => (0, primary, 0),
        Some(Attribute::Intelligence) => (0, 0, primary),
        None => (universal, universal, universal),
    };
    EffectStat::of(StatDelta {
        str_tenths,
        agi_tenths,
        int_tenths,
        ..StatDelta::ZERO
    })
}

/// Phase Boots' active: the speed it gives, and the phasing the modifier carries as a flag.
pub fn phase_boots_active(laying: &Laying<'_>) -> EffectStat {
    let UseSpec::Phase {
        pct, ranged_pct, ..
    } = laying.item(ItemId::PHASE_BOOTS).effect
    else {
        panic!("Phase Boots' active is a phase");
    };
    let pct = match laying.form() {
        PhaseBootsForm::Melee => pct,
        PhaseBootsForm::Ranged => ranged_pct,
    };
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(pct as i16),
        ..StatDelta::ZERO
    })
}

/// The percent an item's slow takes off the movement speed of its victim, between none and all.
fn item_slow(laying: &Laying<'_>, item: ItemId) -> i16 {
    let slow = laying
        .item(item)
        .slow_pct
        .expect("a slowing item names its slow");
    slow.at(laying.item_level()).trunc().clamp(0, 100) as i16
}

/// Rattlecage's slow: movement and attack speed alike.
pub fn rattlecage_slow(laying: &Laying<'_>) -> EffectStat {
    let slow = item_slow(laying, ItemId::RATTLECAGE);
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-slow),
        attack_speed: -slow,
        ..StatDelta::ZERO
    })
}

/// Stormcrafter's slow: movement speed alone.
pub fn stormcrafter_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-item_slow(laying, ItemId::STORMCRAFTER)),
        ..StatDelta::ZERO
    })
}

fn slowed(percent: i32) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(percent.clamp(0, 100) as i16)),
        ..StatDelta::ZERO
    })
}

/// Blood Grenade's slow.
pub fn blood_grenade(laying: &Laying<'_>) -> EffectStat {
    let grenade = laying.item(ItemId::BLOOD_GRENADE).grenade();
    slowed(grenade.map_or(0, |grenade| grenade.slow_pct))
}

/// Dust of Appearance's slow.
pub fn dust_of_appearance(laying: &Laying<'_>) -> EffectStat {
    match laying.item(ItemId::DUST_OF_APPEARANCE).effect {
        UseSpec::Dust { slow_pct, .. } => slowed(slow_pct),
        _ => EffectStat::ZERO,
    }
}

/// Bloodslinger's slow, which falls from its most to its least over the time it lasts.
pub fn bloodslinger(laying: &Laying<'_>) -> EffectStat {
    let UseSpec::Bloodslinger(spec) = laying.item(ItemId::BLOODSLINGER).effect else {
        return EffectStat::ZERO;
    };
    let [least, most] = [spec.slow_min_pct, spec.slow_max_pct].map(|pct| pct.clamp(0, 100));
    let (elapsed, lifetime) = laying.age;
    let left = lifetime.saturating_sub(elapsed) as i32;
    let fading = Fixed::from_ratio((most - least) * left, (lifetime as i32).max(1));
    EffectStat {
        pace: -Fixed::from_int(least) - fading,
        ..EffectStat::ZERO
    }
}

/// Overwhelming Blink's slow of movement and attacks.
pub fn overwhelming_blink(laying: &Laying<'_>) -> EffectStat {
    let UseSpec::Blink {
        on_land:
            Some(BlinkLand::Overwhelming {
                move_slow,
                attack_slow,
                ..
            }),
        ..
    } = laying.item(ItemId::OVERWHELMING_BLINK).effect
    else {
        return EffectStat::ZERO;
    };
    EffectStat::of(StatDelta {
        attack_speed: -(attack_slow as i16),
        ..slowed(move_slow).delta
    })
}

/// The slow of Starforge's burn.
pub fn starforge_frostfire_burn(laying: &Laying<'_>) -> EffectStat {
    slowed(laying.item(ItemId::STARFORGE).value_int("slow_pct"))
}

/// The slow a spell of Caduceus's bearer lays.
pub fn caduceus_slow(laying: &Laying<'_>) -> EffectStat {
    let hit = laying.item(ItemId::CADUCEUS).spell_cast_proc;
    slowed(hit.map_or(0, |hit| hit.enemy_slow_pct))
}

/// The haste a spell of Caduceus's bearer gives an ally.
pub fn caduceus_haste(laying: &Laying<'_>) -> EffectStat {
    let gift = laying.item(ItemId::CADUCEUS).spell_cast_proc;
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(gift.map_or(0, |gift| gift.ally_haste_pct) as i16),
        ..StatDelta::ZERO
    })
}

/// The slow a spell of Phylactery's bearer lays.
pub fn phylactery_slow(laying: &Laying<'_>) -> EffectStat {
    let hit = laying.item(ItemId::PHYLACTERY).spell_cast_proc;
    slowed(hit.map_or(0, |hit| hit.enemy_slow_pct))
}

/// The slow of the quick blows of Echo Sabre and Harpoon.
pub fn echo_sabre_slow(laying: &Laying<'_>) -> EffectStat {
    let Some(strike) = laying.any_item().and_then(|item| item.echo_strike) else {
        return EffectStat::ZERO;
    };
    EffectStat::of(StatDelta {
        attack_speed: -(strike.attack_slow as i16),
        ..slowed(strike.slow_pct).delta
    })
}

/// Unholy Strength once it has ramped up: the armor and slow resistance of Armlet of Mordiggian
/// and of Berserker's Sabatons, and the speed the Sabatons add.
pub fn unholy_strength(laying: &Laying<'_>) -> EffectStat {
    let Some(item) = laying.any_item() else {
        return EffectStat::ZERO;
    };
    let speed = match (item.id, laying.form::<PhaseBootsForm>()) {
        (ItemId::BERSERKERS_SABATONS, PhaseBootsForm::Melee) => "phase_movement_speed",
        (ItemId::BERSERKERS_SABATONS, PhaseBootsForm::Ranged) => "phase_movement_speed_range",
        _ => "",
    };
    EffectStat {
        delta: StatDelta {
            move_speed_bp: percent_to_bp(item.value_int(speed) as i16),
            ..StatDelta::ZERO
        },
        armor: unholy_strength_bonus_armor(item.id, UNHOLY_RAMP_TICKS),
        slow_resist_bp: item.value_int("unholy_bonus_slow_resistance") * 100,
        ..EffectStat::ZERO
    }
}

#[cfg(test)]
mod tests {
    use dotaoss_proto::{Attribute, Attributes, EffectId, ItemId};

    use crate::{Laying, effect_stat, item_def};

    fn laid_by(item: ItemId) -> Laying<'static> {
        let charges = item_def(item).expect("a registered item").charges;
        Laying::unbonused(0).with_item(item, 1, charges)
    }

    fn slow_of(item: ItemId) -> i16 {
        item_def(item)
            .and_then(|def| def.slow_pct)
            .expect("a slowing item")
            .first()
            .int() as i16
    }

    #[test]
    fn rattlecage_slows_movement_and_attack_speed_by_the_scripts_number() {
        let stat = effect_stat(EffectId::RATTLECAGE_SLOW, &laid_by(ItemId::RATTLECAGE))
            .expect("Rattlecage's slow has a table");
        let slow = slow_of(ItemId::RATTLECAGE);
        assert_eq!(stat.delta.move_speed_pct(), -slow);
        assert_eq!(stat.delta.attack_speed, -slow);
    }

    #[test]
    fn stormcrafter_slows_movement_alone_by_the_scripts_number() {
        let stat = effect_stat(EffectId::STORMCRAFTER_SLOW, &laid_by(ItemId::STORMCRAFTER))
            .expect("Stormcrafter's slow has a table");
        assert_eq!(stat.delta.move_speed_pct(), -slow_of(ItemId::STORMCRAFTER));
        assert_eq!(stat.delta.attack_speed, 0);
    }

    #[test]
    fn foragers_stats_gives_a_primary_hero_its_attribute_in_tenths() {
        let stats = item_def(ItemId::FORAGERS_STATS)
            .and_then(|def| def.foraged_stats)
            .expect("Forager's Stats gives stats");
        let points = (stats.primary.first().int() * 10) as i16;
        let laying = laid_by(ItemId::FORAGERS_STATS)
            .with_wearer_attributes(Attributes::ZERO, Some(Attribute::Agility));
        let delta = effect_stat(EffectId::FORAGERS_KIT, &laying)
            .expect("the kit has a table")
            .delta;
        assert_eq!(
            (delta.str_tenths, delta.agi_tenths, delta.int_tenths),
            (0, points, 0)
        );
    }

    #[test]
    fn foragers_stats_gives_a_hero_without_a_primary_a_share_of_each_attribute() {
        let stats = item_def(ItemId::FORAGERS_STATS)
            .and_then(|def| def.foraged_stats)
            .expect("Forager's Stats gives stats");
        let share = (stats.universal.first().0 / 100) as i16;
        let delta = effect_stat(EffectId::FORAGERS_KIT, &laid_by(ItemId::FORAGERS_STATS))
            .expect("the kit has a table")
            .delta;
        assert_eq!(
            (delta.str_tenths, delta.agi_tenths, delta.int_tenths),
            (share, share, share)
        );
    }

    #[test]
    fn the_item_a_laying_names_comes_with_its_level_and_charges() {
        let laying = Laying::unbonused(0).with_item(ItemId::FORAGERS_STATS, 2, 3);
        assert_eq!(
            laying.item(ItemId::FORAGERS_STATS).id,
            ItemId::FORAGERS_STATS
        );
        assert_eq!((laying.item_level(), laying.item_charges()), (2, 3));
    }
}

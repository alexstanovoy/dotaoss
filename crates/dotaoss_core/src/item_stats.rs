//! What the effects items lay do to the stats of their wearer: the tables of the effects an item
//! lays with a stat change. Each reads the numbers of the item's row ([`crate::ItemDef`]) at the
//! item's level.

use dotaoss_proto::{Attribute, EffectId, Fixed, ItemId};

use crate::effect_stat::{effect_forms, faded};
use crate::{
    BlinkLand, Buff, EffectStat, ItemModifier, Laying, OnAttack, Stat, StatDelta,
    UNHOLY_RAMP_TICKS, UseSpec, percent_to_bp, stat_points, unholy_strength_bonus_armor,
};

effect_forms! {
    /// Who wears an item modifier with distinct melee and ranged values (Phase Boots' active,
    /// Berserker's Sabatons, or Mask of Madness's Berserk): a hero that fights up close or from
    /// afar, each with values of its own.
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
    let left = lifetime.saturating_sub(elapsed);
    let fading = faded(Fixed::from_int(most - least), left, lifetime);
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

/// Derives an [`EffectStat`] from the item's declarative modifier or on-attack template when no
/// dedicated hand-written stat table is registered on the effect definition.
pub(crate) fn item_template_stat(effect: EffectId, laying: &Laying<'_>) -> Option<EffectStat> {
    let item = laying.any_item()?;
    // Scoped to the 7 Part 1 pairs until the EFFECT wave un-ignores the remaining 15 effect_stat
    // rows (which exercise the broader `fold_item_buff` arms and `on_attack_template_stat` paths).
    if !matches!(
        (item.key, effect),
        ("item_blight_stone", EffectId::CORRUPTION)
            | ("item_buckler", EffectId::BUCKLER_EFFECT)
            | ("item_desolator", EffectId::DESOLATOR_CORRUPTION)
            | ("item_mask_of_madness", EffectId::MASK_OF_MADNESS_BERSERK)
            | ("item_mekansm", EffectId::MEKANSM_AURA)
            | ("item_pipe", EffectId::PIPE_AURA)
            | ("item_ring_of_basilius", EffectId::RING_OF_BASILIUS_AURA)
    ) {
        return None;
    }
    if let Some(template) = item.modifiers.iter().find(|m| m.effect == effect) {
        return modifier_template_stat(template, laying);
    }
    item.on_attack
        .and_then(|attack| on_attack_template_stat(attack, effect))
}

fn modifier_template_stat(template: &ItemModifier, laying: &Laying<'_>) -> Option<EffectStat> {
    let mut stat = template.delta.map_or(EffectStat::ZERO, EffectStat::of);
    let buff = match (
        template.ranged_buff.as_ref(),
        laying.form::<PhaseBootsForm>(),
    ) {
        (Some(ranged), PhaseBootsForm::Ranged) => ranged,
        _ => &template.buff,
    };
    fold_item_buff(&mut stat, buff, laying.item_level().clamp(1, 4) as u8);
    (stat != EffectStat::ZERO).then_some(stat)
}

fn fold_item_buff(stat: &mut EffectStat, buff: &Buff, level: u8) {
    let bp_per_pct = percent_to_bp(1);
    let get = |kind| buff.get(kind, level);
    let armor = get(Stat::Armor);
    if armor != 0 {
        stat.armor += Fixed::from_int(armor);
    }
    stat.delta.attack_speed = stat
        .delta
        .attack_speed
        .saturating_add(stat_points(get(Stat::AttackSpeed)));
    stat.delta.attack_range = stat
        .delta
        .attack_range
        .saturating_add(stat_points(get(Stat::AttackRange)));
    stat.delta.move_speed = stat
        .delta
        .move_speed
        .saturating_add(stat_points(get(Stat::MoveFlat)));
    stat.delta.move_speed_bp = stat
        .delta
        .move_speed_bp
        .saturating_add(percent_to_bp(stat_points(get(Stat::MovePct))));
    stat.delta.hp_regen_hundredths = stat
        .delta
        .hp_regen_hundredths
        .saturating_add(get(Stat::HpRegen).saturating_mul(10));
    stat.delta.mana_regen_hundredths = stat
        .delta
        .mana_regen_hundredths
        .saturating_add(stat_points(get(Stat::ManaRegen)));
    stat.delta.magic_resist_pct = stat
        .delta
        .magic_resist_pct
        .saturating_add(stat_points(get(Stat::MagicResistPct)));
    stat.delta.damage = stat
        .delta
        .damage
        .saturating_add(stat_points(get(Stat::Damage)));
    stat.delta.damage_bp = stat
        .delta
        .damage_bp
        .saturating_add(get(Stat::DamagePct).saturating_mul(bp_per_pct));
    stat.delta.status_resist_pct = stat
        .delta
        .status_resist_pct
        .saturating_add(stat_points(get(Stat::StatusResistPct)));
    stat.delta.evasion_pct = stat
        .delta
        .evasion_pct
        .saturating_add(stat_points(get(Stat::EvasionPct)));
    stat.slow_resist_bp = stat
        .slow_resist_bp
        .saturating_add(get(Stat::SlowResistPct).saturating_mul(bp_per_pct));
    stat.restoration_cut_bp = stat
        .restoration_cut_bp
        .saturating_add((-get(Stat::RestorationCutPct)).saturating_mul(bp_per_pct));
}

fn on_attack_template_stat(attack: OnAttack, effect: EffectId) -> Option<EffectStat> {
    let bp_per_pct = percent_to_bp(1);
    if attack.effect == effect {
        let stat = EffectStat {
            delta: StatDelta {
                move_speed_bp: percent_to_bp(-stat_points(attack.slow_pct)),
                attack_speed: -stat_points(attack.attack_slow),
                ..StatDelta::ZERO
            },
            armor: -attack.armor,
            restoration_cut_bp: -attack.restoration_cut_pct.saturating_mul(bp_per_pct),
            ..EffectStat::ZERO
        };
        return (stat != EffectStat::ZERO).then_some(stat);
    }
    if attack.magic_resist_cut_effect == Some(effect) && attack.magic_resist_cut_pct != 0 {
        return Some(EffectStat::of(StatDelta {
            magic_resist_pct: -stat_points(attack.magic_resist_cut_pct),
            ..StatDelta::ZERO
        }));
    }
    None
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

    #[test]
    fn mask_of_madness_berserk_uses_melee_and_ranged_forms() {
        use super::PhaseBootsForm;
        use dotaoss_proto::Fixed;

        let mom = crate::item_by_key("item_mask_of_madness").expect("Mask of Madness");
        let base = laid_by(mom);
        assert!(crate::effect_stat::depends_on_form(
            EffectId::MASK_OF_MADNESS_BERSERK,
            &base
        ));

        let melee = effect_stat(
            EffectId::MASK_OF_MADNESS_BERSERK,
            &base.with_form(PhaseBootsForm::Melee),
        )
        .expect("Mask of Madness melee Berserk has a stat row");
        assert_eq!(melee.armor, Fixed::from_int(-7));
        assert_eq!(melee.delta.attack_speed, 100);
        assert_eq!(melee.delta.move_speed_pct(), 12);
        assert_eq!(melee.slow_resist_bp, 3000);

        let ranged = effect_stat(
            EffectId::MASK_OF_MADNESS_BERSERK,
            &base.with_form(PhaseBootsForm::Ranged),
        )
        .expect("Mask of Madness ranged Berserk has a stat row");
        assert_eq!(ranged.armor, Fixed::from_int(-7));
        assert_eq!(ranged.delta.attack_speed, 100);
        assert_eq!(ranged.delta.move_speed_pct(), 6);
        assert_eq!(ranged.slow_resist_bp, 1500);
    }
}

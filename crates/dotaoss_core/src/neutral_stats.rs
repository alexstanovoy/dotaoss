//! What the effects neutral creep abilities lay do to the stats of their wearer: the tables of
//! those effects, which read the numbers of the ability's script
//! ([`neutral_data`](crate::neutral_data)) at the ability's level.

use dotaoss_proto::Fixed;

use crate::ability_neutral::{ICE_ARMOR_ATTACK_SLOW, ICE_ARMOR_MOVE_SLOW};
use crate::effect_stat::effect_forms;
use crate::neutral_data::{
    BOTA_ODOBENUS_SNOWBALL_SHOT, HARPY_SCOUT_TAKE_OFF, OGRE_MAGI_FROST_ARMOR, SATYR_TRICKSTER_PURGE,
};
use crate::{
    EffectStat, Laying, NeutralAbility, ScriptValue, Stat, StatDelta, percent_to_bp, spell_buff,
    stat_points,
};

effect_forms! {
    /// Whether a neutral aura whose value differs between heroes and creeps sits on a hero or a
    /// creep (Centaur Outrunner Cloak Aura).
    WearerForm { Hero, Creep }
}

fn neutral_buff(laying: &Laying<'_>, ability: NeutralAbility) -> EffectStat {
    let level = laying.neutral_level(ability).clamp(1, 4) as u8;
    spell_buff(ability).map_or(EffectStat::ZERO, |buff| {
        let mut stat = EffectStat::of_buff_at(&buff, level);
        stat.delta.damage_bp = percent_to_bp(stat_points(buff.get(Stat::DamagePct, level)));
        stat
    })
}

fn neutral_armor_buff(laying: &Laying<'_>, ability: NeutralAbility) -> EffectStat {
    let mut stat = neutral_buff(laying, ability);
    stat.armor = Fixed::from_ratio(i32::from(stat.delta.armor_tenths), 10);
    stat
}

/// The movement speed Take Off costs, in percent, by level.
const TAKE_OFF_MOVE_PENALTY: ScriptValue =
    ScriptValue::of(HARPY_SCOUT_TAKE_OFF.value("move_speed_penalty"));

/// The bonus armor Ogre Frostmage's Ice Armor grants, by level.
const ICE_ARMOR_BONUS: ScriptValue = ScriptValue::of(OGRE_MAGI_FROST_ARMOR.value("armor_bonus"));

/// A Harpy Scout flying: its movement speed falls.
pub fn harpy_take_off(laying: &Laying<'_>) -> EffectStat {
    let level = laying.neutral_level(NeutralAbility::TakeOff);
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(TAKE_OFF_MOVE_PENALTY.at(level).trunc() as i16)),
        ..StatDelta::ZERO
    })
}

/// The bonus armor Ogre Frostmage's Ice Armor lays on an ally.
pub fn ogre_frost_armor(laying: &Laying<'_>) -> EffectStat {
    let level = laying.neutral_level(NeutralAbility::IceArmor);
    EffectStat::of(StatDelta {
        armor_tenths: (ICE_ARMOR_BONUS.at(level).trunc() * 10) as i16,
        ..StatDelta::ZERO
    })
}

/// The slow an Ogre Magi's Ice Armor lays on whoever strikes its bearer: movement and attack
/// speed, each by the script's own (negative) number.
pub fn ogre_frost_armor_slow(laying: &Laying<'_>) -> EffectStat {
    let level = laying.neutral_level(NeutralAbility::IceArmor);
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(ICE_ARMOR_MOVE_SLOW.at(level).trunc() as i16),
        attack_speed: ICE_ARMOR_ATTACK_SLOW.at(level).trunc() as i16,
        ..StatDelta::ZERO
    })
}

/// The initial slow Book of the Dead's Demonic Archer Purge lays on an enemy.
pub fn necronomicon_archer_purge(_laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            -(dotaoss_data::measured::NECRONOMICON_ARCHER_PURGE_START_PCT as i16),
        ),
        ..StatDelta::ZERO
    })
}

/// Book of the Dead's Demonic Archer Aura movement speed bonus by rank.
pub fn necronomicon_archer_aura(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(crate::necronomicon_archer_aura(
        (laying.rank.min(254) + 1) as u8,
    ))
}

/// Kobold Taskmaster Speed Aura movement speed bonus.
pub fn kobold_speed_aura(laying: &Laying<'_>) -> EffectStat {
    neutral_buff(laying, NeutralAbility::SpeedAura)
}

/// Gnoll Assassin Envenomed Weapon health regeneration reduction.
pub fn gnoll_envenomed_weapon(laying: &Laying<'_>) -> EffectStat {
    neutral_buff(laying, NeutralAbility::EnvenomedWeapon)
}

/// Ghost Frost Attack movement and attack speed slow.
pub fn ghost_frost_attack(laying: &Laying<'_>) -> EffectStat {
    neutral_buff(laying, NeutralAbility::FrostAttack)
}

/// Centaur Outrunner / Mud Golem Cloak Aura magic resistance (hero vs creep form).
pub fn cloak_aura(laying: &Laying<'_>) -> EffectStat {
    let level = laying.neutral_level(NeutralAbility::CloakAura).clamp(1, 4) as u8;
    let resist = spell_buff(NeutralAbility::CloakAura).map_or(0, |buff| match laying.form() {
        WearerForm::Hero => buff.get(Stat::MagicResistPct, level),
        WearerForm::Creep => buff.get(Stat::MagicResistCreepPct, level),
    });
    EffectStat::of(StatDelta {
        magic_resist_pct: stat_points(resist),
        ..StatDelta::ZERO
    })
}

/// Alpha Wolf Packleader's Aura bonus base attack damage.
pub fn alpha_wolf_command_aura(laying: &Laying<'_>) -> EffectStat {
    neutral_buff(laying, NeutralAbility::PackleadersAura)
}

/// Hill Troll Priest / Satyr Soulstealer Mana Aura mana regeneration.
pub fn mana_aura(laying: &Laying<'_>) -> EffectStat {
    neutral_buff(laying, NeutralAbility::ManaAura)
}

/// Satyr Tormenter Unholy Aura health regeneration.
pub fn unholy_aura(laying: &Laying<'_>) -> EffectStat {
    neutral_buff(laying, NeutralAbility::UnholyAura)
}

/// Hellbear Swiftness Aura attack speed bonus.
pub fn swiftness_aura(laying: &Laying<'_>) -> EffectStat {
    neutral_buff(laying, NeutralAbility::SwiftnessAura)
}

/// Hellbear Death Throe: Rush attack speed bonus.
pub fn death_throe_rush(laying: &Laying<'_>) -> EffectStat {
    neutral_buff(laying, NeutralAbility::DeathThroeRush)
}

/// Hellbear Smasher Thunder Clap movement and attack speed slow.
pub fn thunder_clap(laying: &Laying<'_>) -> EffectStat {
    neutral_buff(laying, NeutralAbility::ThunderClap)
}

/// Hellbear Smasher Death Throe: Power bonus base attack damage.
pub fn death_throe_power(laying: &Laying<'_>) -> EffectStat {
    neutral_buff(laying, NeutralAbility::DeathThroePower)
}

/// Enraged Wildkin Toughness Aura bonus armor.
pub fn toughness_aura(laying: &Laying<'_>) -> EffectStat {
    neutral_armor_buff(laying, NeutralAbility::ToughnessAura)
}

/// Black Drake Magic Amplification Aura incoming spell damage amplification.
pub fn magic_amplification_aura(laying: &Laying<'_>) -> EffectStat {
    neutral_buff(laying, NeutralAbility::MagicAmplificationAura)
}

/// Black Dragon Dragonhide Aura bonus armor.
pub fn dragonhide_aura(laying: &Laying<'_>) -> EffectStat {
    neutral_buff(laying, NeutralAbility::DragonhideAura)
}

/// Ancient Rock Golem Weakening Aura armor reduction.
pub fn weakening_aura(laying: &Laying<'_>) -> EffectStat {
    neutral_armor_buff(laying, NeutralAbility::WeakeningAura)
}

/// Small Thunder Lizard Wardrums Aura attack speed bonus.
pub fn wardrums_aura(laying: &Laying<'_>) -> EffectStat {
    neutral_buff(laying, NeutralAbility::WarDrumsAura)
}

/// Big Thunder Lizard Slam movement and attack speed slow.
pub fn thunder_lizard_slam(laying: &Laying<'_>) -> EffectStat {
    neutral_buff(laying, NeutralAbility::Slam)
}

/// Big Thunder Lizard Frenzy attack speed bonus.
pub fn thunder_lizard_frenzy(laying: &Laying<'_>) -> EffectStat {
    neutral_buff(laying, NeutralAbility::Frenzy)
}

/// Ancient Prowler Acolyte Spawnlord Aura health regeneration.
pub fn prowler_aura(laying: &Laying<'_>) -> EffectStat {
    neutral_buff(laying, NeutralAbility::ProwlerAura)
}

/// Ancient Prowler Shaman Desecrate base armor reduction.
pub fn desecrate(laying: &Laying<'_>) -> EffectStat {
    neutral_buff(laying, NeutralAbility::Desecrate)
}

/// Grown Frog Riverborn Aura movement speed and outgoing damage bonus.
pub fn riverborn_aura(laying: &Laying<'_>) -> EffectStat {
    neutral_buff(laying, NeutralAbility::RiverbornAura)
}

/// Skeleton Warrior Rally bonus attack damage.
pub fn hill_troll_rally(laying: &Laying<'_>) -> EffectStat {
    neutral_buff(laying, NeutralAbility::Rally)
}

/// Wildkin Tornado Tempest movement and attack speed slow.
pub fn tornado_tempest(laying: &Laying<'_>) -> EffectStat {
    neutral_buff(laying, NeutralAbility::Tempest)
}

/// Satyr Banisher Purge initial movement speed slow.
pub fn satyr_purge(laying: &Laying<'_>) -> EffectStat {
    // Validates that the laying names Satyr Banisher Purge.
    let _ = laying.neutral_level(NeutralAbility::Purge);
    let slow = SATYR_TRICKSTER_PURGE.first("base_slow").int().clamp(0, 100) as i16;
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-slow),
        ..StatDelta::ZERO
    })
}

/// Odobenus Blight armor reduction.
pub fn odobenus_blight(laying: &Laying<'_>) -> EffectStat {
    neutral_buff(laying, NeutralAbility::OdobenusBlight)
}

/// Eimermole Miner's Aura health restoration reduction.
pub fn miners_aura(laying: &Laying<'_>) -> EffectStat {
    neutral_buff(laying, NeutralAbility::MinersAura)
}

/// Ogre Seal Pup Disapproval Aura movement speed slow.
pub fn seal_disapproval_aura(laying: &Laying<'_>) -> EffectStat {
    neutral_buff(laying, NeutralAbility::SealDisapprovalAura)
}

/// Eimermole Foreman Miner's Slam movement speed slow.
pub fn miners_slam(laying: &Laying<'_>) -> EffectStat {
    neutral_buff(laying, NeutralAbility::MinersSlam)
}

/// Warpine Raider Seed Shot movement speed slow.
pub fn seed_shot_slow(_laying: &Laying<'_>) -> EffectStat {
    let slow = BOTA_ODOBENUS_SNOWBALL_SHOT
        .first("slow")
        .int()
        .clamp(0, 100) as i16;
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-slow),
        ..StatDelta::ZERO
    })
}

/// Ogre Seal Flop movement speed slow.
pub fn seal_flop_slow(laying: &Laying<'_>) -> EffectStat {
    neutral_buff(laying, NeutralAbility::SealFlop)
}

#[cfg(test)]
mod tests {
    use dotaoss_proto::EffectId;

    use crate::neutral_data::{HARPY_SCOUT_TAKE_OFF, OGRE_MAGI_FROST_ARMOR};
    use crate::{Laying, NeutralAbility, ScriptValue, effect_stat};

    #[test]
    fn take_off_slows_by_the_scripts_penalty_of_the_level() {
        for level in 1..=4u8 {
            let laying = Laying::unbonused(0).with_neutral(NeutralAbility::TakeOff, level);
            let stat = effect_stat(EffectId::HARPY_TAKE_OFF, &laying).expect("a table");
            assert_eq!(
                i32::from(stat.delta.move_speed_pct()),
                -ScriptValue::of(HARPY_SCOUT_TAKE_OFF.value("move_speed_penalty"))
                    .at(usize::from(level))
                    .int(),
                "level {level}"
            );
        }
    }

    #[test]
    fn ice_armor_buff_grants_the_scripts_bonus_armor_of_the_level() {
        for level in 1..=4u8 {
            let laying = Laying::unbonused(0).with_neutral(NeutralAbility::IceArmor, level);
            let stat = effect_stat(EffectId::OGRE_MAGI_FROST_ARMOR, &laying).expect("a table");
            assert_eq!(
                i32::from(stat.delta.armor_tenths),
                ScriptValue::of(OGRE_MAGI_FROST_ARMOR.value("armor_bonus"))
                    .at(usize::from(level))
                    .int()
                    * 10,
                "level {level}"
            );
        }
    }

    #[test]
    fn ice_armors_slow_is_the_scripts_number_of_the_level() {
        for level in 1..=4u8 {
            let laying = Laying::unbonused(0).with_neutral(NeutralAbility::IceArmor, level);
            let stat = effect_stat(EffectId::OGRE_MAGI_FROST_ARMOR_SLOW, &laying).expect("a table");
            let at = usize::from(level);
            assert_eq!(
                i32::from(stat.delta.move_speed_pct()),
                ScriptValue::of(OGRE_MAGI_FROST_ARMOR.value("movespeed_slow"))
                    .at(at)
                    .int(),
                "level {level}"
            );
            assert_eq!(
                i32::from(stat.delta.attack_speed),
                ScriptValue::of(OGRE_MAGI_FROST_ARMOR.value("attackspeed_slow"))
                    .at(at)
                    .int(),
                "level {level}"
            );
        }
    }

    #[test]
    fn cloak_aura_uses_hero_and_creep_forms() {
        use super::WearerForm;
        let base = Laying::unbonused(0).with_neutral(NeutralAbility::CloakAura, 1);
        assert!(crate::effect_stat::depends_on_form(EffectId(29), &base));
        let hero = effect_stat(EffectId(29), &base.with_form(WearerForm::Hero)).expect("a table");
        let creep = effect_stat(EffectId(29), &base.with_form(WearerForm::Creep)).expect("a table");
        assert_eq!(hero.delta.magic_resist_pct, 10);
        assert_eq!(creep.delta.magic_resist_pct, 20);
    }

    #[test]
    fn black_drake_and_odobenus_blight_scale_across_all_four_levels() {
        let amps: Vec<i16> = (1..=4u8)
            .map(|level| {
                let laying = Laying::unbonused(0)
                    .with_neutral(NeutralAbility::MagicAmplificationAura, level);
                effect_stat(EffectId(40), &laying)
                    .expect("a table")
                    .spell_amp_taken_pct
            })
            .collect();
        assert_eq!(amps, [5, 6, 7, 9]);

        let blights: Vec<i16> = (1..=4u8)
            .map(|level| {
                let laying =
                    Laying::unbonused(0).with_neutral(NeutralAbility::OdobenusBlight, level);
                effect_stat(EffectId(127), &laying)
                    .expect("a table")
                    .delta
                    .armor_tenths
            })
            .collect();
        assert_eq!(blights, [-20, -30, -40, -50]);
    }

    #[test]
    fn neutral_armor_buffs_do_not_double_count_in_sums() {
        use crate::Sums;
        use dotaoss_proto::Fixed;

        let toughness_id =
            crate::spell_effect(NeutralAbility::ToughnessAura).expect("toughness aura effect");
        let toughness_stat = effect_stat(
            toughness_id,
            &Laying::unbonused(0).with_neutral(NeutralAbility::ToughnessAura, 1),
        )
        .expect("a table");
        let mut sums = Sums::default();
        sums.add(&toughness_stat, 1);
        assert_eq!(sums.armor, Fixed::from_int(3));

        let weakening_id =
            crate::spell_effect(NeutralAbility::WeakeningAura).expect("weakening aura effect");
        for (level, expected) in (1..=4u8).zip([-3, -4, -5, -6]) {
            let stat = effect_stat(
                weakening_id,
                &Laying::unbonused(0).with_neutral(NeutralAbility::WeakeningAura, level),
            )
            .expect("a table");
            let mut w = Sums::default();
            w.add(&stat, 1);
            assert_eq!(w.armor, Fixed::from_int(expected), "level {level}");
        }
    }
}

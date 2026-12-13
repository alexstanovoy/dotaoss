//! Undying (`npc_dota_hero_undying`) at Dota 7.42's numbers.

pub mod data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::ability::{BlockTiming, TargetFilter};
use crate::effect::{buff, debuff, dispellable_debuff, strong_debuff};
use crate::hero_data::{ability_from_data, unit_from_hero_data};
use crate::heroes::HeroEntry;
use crate::unit::BARE_UNIT;
use crate::{AbilityDef, EffectDef, GoldRange, HeroDef, HitCount, UnitDef};

include!(concat!(env!("OUT_DIR"), "/hero_undying.rs"));

#[cfg(test)]
#[test]
fn tombstone_and_zombie_fields_follow_their_unit_rows() {
    let rows = [
        (&TOMBSTONE_UNITS[0], UNDYING_TOMBSTONE_1_UNIT),
        (&TOMBSTONE_UNITS[1], UNDYING_TOMBSTONE_2_UNIT),
        (&TOMBSTONE_UNITS[2], UNDYING_TOMBSTONE_3_UNIT),
        (&TOMBSTONE_UNITS[3], UNDYING_TOMBSTONE_4_UNIT),
        (&TOMBSTONE_ZOMBIE_UNIT, UNDYING_TOMBSTONE_ZOMBIE_UNIT),
    ];
    for (unit, row) in rows {
        for (field, actual) in [
            ("StatusHealth", unit.max_hp),
            ("ArmorPhysical", unit.armor),
            ("MagicalResistance", unit.magic_resist_pct),
            ("VisionDaytimeRange", unit.day_vision),
            ("VisionNighttimeRange", unit.night_vision),
            ("BountyGoldMin", unit.bounty_gold.min),
            ("BountyGoldMax", unit.bounty_gold.max),
            ("BountyXP", unit.bounty_xp),
            ("MovementSpeed", unit.move_speed),
        ] {
            assert_eq!(actual, row.first(field).int(), "{} {field}", row.key);
        }
    }
    let zombie = &TOMBSTONE_ZOMBIE_UNIT;
    let row = UNDYING_TOMBSTONE_ZOMBIE_UNIT;
    for (field, actual) in [
        ("AttackDamageMin", zombie.damage),
        ("AttackDamageMax", zombie.damage + zombie.damage_spread),
        ("AttackRange", zombie.attack_range),
        ("AttackAcquisitionRange", zombie.acquisition),
    ] {
        assert_eq!(actual, row.first(field).int(), "{} {field}", row.key);
    }
    assert_eq!(zombie.attack_time, row.first("AttackRate").secs().0);
    assert_eq!(
        zombie.attack_point,
        row.first("AttackAnimationPoint").secs().0
    );
}

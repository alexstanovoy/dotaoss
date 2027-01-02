//! The units that a spell or an item raises, and what raises each.

use std::sync::OnceLock;

use dotaoss_proto::{AbilityId, Inflictor, ItemId, Team, UnitTemplateId};

use crate::heroes::{
    beastmaster, bex, brewmaster, broodmother, chen, clinkz, crystal_maiden, elder_titan, enigma,
    furion, grimstroke, gyrocopter, invoker, juggernaut, keeper_of_the_light, lich, lone_druid,
    lycan, phoenix, pugna, rattletrap, shadow_shaman, techies, templar_assassin, tidehunter,
    tinker, undying, venomancer, visage, warlock, weaver, wraith_king, zeus,
};
use crate::{NeutralAbility, UnitDef};

const fn by(ability: AbilityId) -> Option<Inflictor> {
    Some(Inflictor::Ability(ability))
}

const fn one(unit: &'static UnitDef) -> &'static [UnitDef] {
    std::slice::from_ref(unit)
}

/// Every unit a spell or an item raises, those of its levels together, with what raises them when
/// it is always the same: a Treant comes of more than one spell of Nature's Prophet's.
#[rustfmt::skip]
pub static RAISED_UNITS: &[(&[UnitDef], Option<Inflictor>)] = &[
    (&beastmaster::RAZORBACK_UNITS, by(AbilityId::SUMMON_RAZORBACK)),
    (&beastmaster::RAPTOR_UNITS, by(AbilityId::SUMMON_RAPTOR)),
    (one(&beastmaster::THUNDERHIDE_UNIT), by(AbilityId::SUMMON_THUNDERHIDE)),
    (one(&bex::BEX_COSMIC_HORROR_UNIT), by(AbilityId::BEX_COSMIC_HORRORS)),
    (one(&bex::BEX_COSMIC_HORROR_LESSER_UNIT), None),
    (one(&bex::BEX_TENDRIL_UNIT), None),
    (brewmaster::BREWLING_UNITS.as_flattened(), by(AbilityId::PRIMAL_SPLIT)),
    (&broodmother::SPIDERLING_UNITS, by(AbilityId::SPAWN_SPIDERLINGS)),
    (one(&broodmother::SPIDERITE_UNIT), None),
    (one(&broodmother::WEB_UNIT), by(AbilityId::SPIN_WEB)),
    (one(&chen::CHEN_ZEALOT_UNIT), by(AbilityId::ZEALOT)),
    (one(&clinkz::SKELETON_ARCHER_UNIT), by(AbilityId::SKELETON_WALK)),
    (one(&crystal_maiden::CRYSTAL_CLONE_UNIT), None),
    (one(&elder_titan::ASTRAL_SPIRIT_UNIT), by(AbilityId::ANCESTRAL_SPIRIT)),
    (&enigma::EIDOLON_UNITS, by(AbilityId::DEMONIC_CONVERSION)),
    (one(&furion::TREANT_UNIT), None),
    (one(&grimstroke::PHANTOM_UNIT), by(AbilityId::PHANTOMS_EMBRACE)),
    (one(&gyrocopter::HOMING_MISSILE_UNIT), by(AbilityId::HOMING_MISSILE)),
    (invoker::FORGED_SPIRIT_UNITS.as_flattened(), by(AbilityId::FORGE_SPIRIT)),
    (one(&juggernaut::HEALING_WARD_UNIT), by(AbilityId::HEALING_WARD)),
    (one(&keeper_of_the_light::WILL_O_WISP_UNIT), by(AbilityId::WILL_O_WISP)),
    (one(&lich::ICE_SPIRE_UNIT), None),
    (one(&lone_druid::SPIRIT_BEAR_UNIT), by(AbilityId::SPIRIT_BEAR)),
    (&lycan::LYCAN_WOLF_UNITS, by(AbilityId::SUMMON_WOLVES)),
    (one(&phoenix::PHOENIX_SUN_UNIT), by(AbilityId::SUPERNOVA)),
    (one(&pugna::NETHER_WARD_UNIT), by(AbilityId::NETHER_WARD)),
    (one(&rattletrap::POWER_COG_UNIT), by(AbilityId::POWER_COGS)),
    (one(&shadow_shaman::SERPENT_WARD_UNIT), None),
    (one(&techies::MAD_BARREL_UNIT), by(AbilityId::MUTUALLY_ASSURED_DESTRUCTION)),
    (one(&techies::PROXIMITY_MINE_UNIT), by(AbilityId::PROXIMITY_MINES)),
    (one(&templar_assassin::PSIONIC_TRAP_UNIT), by(AbilityId::PSIONIC_TRAP)),
    (one(&tidehunter::DEAD_IN_THE_WATER_ANCHOR), None),
    (&tinker::TURRET_UNITS, by(AbilityId::DEPLOY_TURRETS)),
    (&undying::TOMBSTONE_UNITS, by(AbilityId::TOMBSTONE)),
    (one(&undying::TOMBSTONE_ZOMBIE_UNIT), by(AbilityId::UNDYING_BITE)),
    (one(&venomancer::PLAGUE_WARD_UNIT), by(AbilityId::PLAGUE_WARD)),
    (&visage::VISAGE_FAMILIAR_UNITS, by(AbilityId::SUMMON_FAMILIARS)),
    (&warlock::WARLOCK_GOLEM_UNITS, by(AbilityId::CHAOTIC_OFFERING)),
    (one(&warlock::WARLOCK_IMP_UNIT), None),
    (one(&weaver::SWARM_BEETLE_UNIT), by(AbilityId::THE_SWARM)),
    (one(&wraith_king::SKELETON_WARRIOR_UNIT), by(AbilityId::BONE_GUARD)),
    (one(&zeus::NIMBUS_UNIT), None),
    (one(&crate::DEATH_WARD_UNIT), by(AbilityId::DEATH_WARD)),
    (one(&crate::FIRE_REMNANT_UNIT), by(AbilityId::FIRE_REMNANT)),
    (one(&crate::REMNANT_UNIT), by(AbilityId::STONE_CALLER)),
    (one(&crate::NECRONOMICON_ARCHER), None),
    (one(&crate::NECRONOMICON_WARRIOR), None),
    (one(&crate::RADIGULL_EGG), by(NeutralAbility::Eggstremism.id())),
    (&crate::BANNERS, Some(Inflictor::Item(ItemId::ROSHANS_BANNER))),
];

/// The definition of the raised unit a view names by its template, the first level's where levels
/// share one template. O(log raised units).
#[must_use]
pub fn raised_unit_definition(template: UnitTemplateId) -> Option<&'static UnitDef> {
    static BY_TEMPLATE: OnceLock<Vec<(u16, &'static UnitDef)>> = OnceLock::new();
    let rows = BY_TEMPLATE.get_or_init(|| {
        let mut rows: Vec<_> = RAISED_UNITS
            .iter()
            .flat_map(|&(levels, _)| levels)
            .flat_map(|unit| {
                [Team::Radiant, Team::Dire]
                    .into_iter()
                    .filter_map(|side| crate::template_key(unit, side))
                    .filter_map(UnitTemplateId::of_key)
                    .map(move |template| (template.0, unit))
            })
            .collect();
        rows.sort_by_key(|&(template, _)| template);
        rows.dedup_by_key(|&mut (template, _)| template);
        rows
    });
    let at = rows
        .binary_search_by_key(&template.0, |&(template, _)| template)
        .ok()?;
    Some(rows[at].1)
}

/// Whether a summoned unit is driven purely by AI or a fixed script and never accepts player
/// orders (`IsControllableByAnyPlayer() == false` or `IsCommandRestricted() == true`).
#[must_use]
pub const fn is_uncontrollable_summon(def: &UnitDef) -> bool {
    !def.takes_orders
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A view names a raised unit by its template alone, so what is read off the definition has to
    /// be the same for every level that shares it.
    #[test]
    fn units_sharing_a_template_throw_at_one_speed() {
        for unit in RAISED_UNITS.iter().flat_map(|&(levels, _)| levels) {
            for side in [Team::Radiant, Team::Dire] {
                let Some(key) = crate::template_key(unit, side) else {
                    continue;
                };
                let template = UnitTemplateId::of_key(key).expect("a registered template");
                let found = raised_unit_definition(template).expect("a raised unit");
                assert_eq!(found.projectile_speed, unit.projectile_speed, "{key}");
            }
        }
    }

    #[test]
    fn uncontrollable_summons_match_takes_orders_flag() {
        let uncontrollable: &[&UnitDef] = &[
            &beastmaster::RAPTOR_UNITS[0],
            &bex::BEX_TENDRIL_UNIT,
            &clinkz::SKELETON_ARCHER_UNIT,
            &crystal_maiden::CRYSTAL_CLONE_UNIT,
            &grimstroke::PHANTOM_UNIT,
            &gyrocopter::HOMING_MISSILE_UNIT,
            &keeper_of_the_light::WILL_O_WISP_UNIT,
            &lich::ICE_SPIRE_UNIT,
            &phoenix::PHOENIX_SUN_UNIT,
            &rattletrap::POWER_COG_UNIT,
            &tinker::TURRET_UNITS[0],
            &tinker::TURRET_UNITS[3],
            &undying::TOMBSTONE_ZOMBIE_UNIT,
            &warlock::WARLOCK_IMP_UNIT,
            &weaver::SWARM_BEETLE_UNIT,
            &wraith_king::SKELETON_WARRIOR_UNIT,
            &wraith_king::SKELETON_WARRIOR_REINCARNATED_UNIT,
            &crate::RADIGULL_EGG,
            &crate::FIRE_REMNANT_UNIT,
            &crate::REMNANT_UNIT,
        ];
        for unit in uncontrollable {
            assert!(is_uncontrollable_summon(unit), "{:?}", unit.template);
        }

        let controllable: &[&UnitDef] = &[
            &zeus::NIMBUS_UNIT,
            &pugna::NETHER_WARD_UNIT,
            &techies::PROXIMITY_MINE_UNIT,
            &undying::TOMBSTONE_UNITS[0],
            &tidehunter::DEAD_IN_THE_WATER_ANCHOR,
            &crate::BANNERS[0],
            &lone_druid::SPIRIT_BEAR_UNIT,
            &warlock::WARLOCK_GOLEM_UNITS[0],
            &visage::VISAGE_FAMILIAR_UNITS[0],
            &lycan::LYCAN_WOLF_UNITS[0],
            &furion::TREANT_UNIT,
            &enigma::EIDOLON_UNITS[0],
        ];
        for unit in controllable {
            assert!(!is_uncontrollable_summon(unit), "{:?}", unit.template);
        }
    }
}

//! Every table row is its line of the protocol's id registry: the same id,
//! the same key, the same liveness, and no line without a row.

use dotaoss_proto::{IdSpace, registered};

use crate::{ABILITIES, EFFECTS, HEROES, ITEMS, NEUTRALS};

/// The rows of a table as `(id, key, retired)` are the registry's lines of
/// `space`, both ways.
fn rows_are_the_registry(space: IdSpace, rows: impl Iterator<Item = (u16, &'static str, bool)>) {
    let mut rows: Vec<_> = rows.collect();
    rows.sort_unstable();
    let mut lines: Vec<_> = registered(space)
        .map(|line| (line.id, line.name, line.retired))
        .collect();
    lines.sort_unstable();
    assert_eq!(
        rows, lines,
        "{space:?}: the table and registry/ids.txt differ"
    );
}

#[test]
fn every_row_is_its_registry_line() {
    rows_are_the_registry(
        IdSpace::Hero,
        HEROES.iter().map(|row| (row.id.0, row.key, false)),
    );
    rows_are_the_registry(
        IdSpace::Ability,
        ABILITIES
            .iter()
            .filter(|row| !row.key.is_empty())
            .map(|row| (row.id.0, row.key, row.retired))
            .chain(
                crate::REPLAY_ABILITY_IDS
                    .iter()
                    .map(|(id, key)| (id.0, *key, false)),
            ),
    );
    rows_are_the_registry(
        IdSpace::Item,
        ITEMS.iter().map(|row| (row.id.0, row.key, row.retired)),
    );
    rows_are_the_registry(
        IdSpace::Effect,
        EFFECTS.iter().map(|row| (row.id.0, row.key, row.retired)),
    );
    rows_are_the_registry(
        IdSpace::Neutral,
        NEUTRALS
            .iter()
            .map(|row| (row.kind.id().0, row.unit, false)),
    );
}

/// Walkability is said of a kind, never read off a size: the Shrine of Wisdom alone is walked
/// onto, and no other kind, however small its hull, is taken for walkable.
#[test]
fn only_the_shrine_of_wisdom_is_walked_onto() {
    let walkable: Vec<_> = crate::UNIT_KINDS
        .iter()
        .filter(|def| def.walkable)
        .map(|def| def.kind)
        .collect();
    assert_eq!(walkable, [dotaoss_proto::UnitKind::Shrine]);
}

#[test]
fn map_volumes_reject_extreme_wire_coordinates_without_overflow() {
    use dotaoss_proto::{Fixed, Vec2};
    for raw in [i32::MIN, i32::MAX] {
        let at = Vec2 {
            x: Fixed { raw },
            y: Fixed { raw },
        };
        assert!(crate::DOTA_NO_WARDS.iter().all(|zone| !zone.contains(at)));
        assert!(crate::DOTA_BOSS_ZONES.iter().all(|zone| !zone.contains(at)));
    }
}

#[test]
fn replaced_neutral_spells_keep_their_old_wire_identity() {
    use dotaoss_proto::AbilityId;

    use crate::{NeutralAbility, NeutralKind, ability_def};

    for id in [AbilityId(97), AbilityId(98), AbilityId(99)] {
        assert!(ability_def(id).is_none(), "{id:?} must stay retired");
        assert!(NeutralAbility::of(id).is_none(), "{id:?} must stay retired");
    }
    let kobold = NeutralKind::KoboldTunneler.neutral().abilities[0];
    assert_eq!(kobold.id(), AbilityId(19));
    assert_eq!(kobold.entry().def.key, "kobold_disarm");
    let frostmage = NeutralKind::OdobenusFrostmage.neutral().abilities[0];
    assert_eq!(frostmage.id(), AbilityId(53));
    assert_eq!(frostmage.entry().def.key, "warpine_raider_seed_shot");
    let dragon = NeutralKind::BlackDragon.neutral().abilities[0];
    assert_eq!(dragon.id(), AbilityId(55));
    assert_eq!(dragon.entry().def.key, "black_dragon_fireball");
}

#[test]
fn dazzle_nothl_projection_and_end_are_clone_body_abilities() {
    use dotaoss_proto::AbilityId;

    assert!(crate::fields_clone_bodies(AbilityId::DIVIDED_WE_STAND));
    assert!(crate::fields_clone_bodies(AbilityId::TEMPEST_DOUBLE));
    assert!(
        crate::fields_clone_bodies(AbilityId::NOTHL_PROJECTION),
        "Dazzle Nothl Projection soul is a controllable clone body, not an illusion"
    );
    assert!(
        crate::fields_clone_bodies(AbilityId::NOTHL_PROJECTION_END),
        "Dazzle soul HUD carries NOTHL_PROJECTION_END in place of NOTHL_PROJECTION"
    );
}

#[test]
fn meepo_divided_we_stand_learns_at_3_10_17_24_with_max_level_4() {
    use dotaoss_proto::AbilityId;

    let def = crate::ability_def(AbilityId::DIVIDED_WE_STAND).expect("Divided We Stand");
    assert_eq!(
        def.max_level, 4,
        "Dota 7.42a Divided We Stand has 4 ranks (tooltip_clones 1 2 3 4)"
    );
    let floors: Vec<u8> = (0..def.max_level)
        .map(|rank| crate::level_floor(def, rank))
        .collect();
    assert_eq!(
        floors,
        vec![3, 10, 17, 24],
        "Dota 7.42a Divided We Stand learns at hero levels 3, 10, 17, 24"
    );
}

#[test]
fn windrunner_gale_force_uses_vector_aim() {
    use dotaoss_proto::{AbilityId, Aim, Target, Vec2};

    let def = crate::ability_def(AbilityId::GALE_FORCE).expect("Gale Force");
    assert_eq!(
        def.aim,
        Aim::Vector,
        "Dota 7.42a Gale Force uses DOTA_ABILITY_BEHAVIOR_VECTOR_TARGETING"
    );
    assert!(crate::ability_aimed_right(
        def,
        &Target::Vector {
            start: Vec2::from_ints(100, 100),
            end: Vec2::from_ints(300, 100),
        }
    ));
}

#[test]
fn item_modifier_keys_belong_to_the_items_that_apply_them() {
    use std::collections::BTreeMap;

    let shared: &[(&str, &[&str])] = &[
        (
            "modifier_item_ring_of_basilius_effect",
            &["item_ring_of_basilius", "item_arcane_boots"],
        ),
        (
            "modifier_item_mekansm_noheal",
            &["item_mekansm", "item_guardian_greaves"],
        ),
        (
            "modifier_item_buckler_effect",
            &["item_buckler", "item_crimson_guard"],
        ),
        (
            "modifier_item_pavise_shield",
            &["item_pavise", "item_solar_crest"],
        ),
        ("modifier_ghost_state", &["item_crellas_crozier"]),
        ("modifier_bashed", &["item_abyssal_blade"]),
    ];
    let mut owners = BTreeMap::new();
    for item in &ITEMS {
        for modifier in item.modifiers {
            let effect = crate::effect_def(modifier.effect).expect("registered item effect");
            if let Some((_, family)) = shared.iter().find(|(key, _)| *key == effect.key) {
                assert!(
                    family.contains(&item.key),
                    "{} does not belong to {}",
                    item.key,
                    effect.key
                );
                continue;
            }
            let owner_key = match item.key {
                "item_gungir" => "gungnir",
                "item_orchid" => "orchid_malevolence",
                key => key.trim_start_matches("item_"),
            };
            let modifier_key = effect
                .key
                .trim_start_matches("modifier_")
                .trim_start_matches("item_");
            assert!(
                modifier_key
                    .strip_prefix(owner_key)
                    .is_some_and(|suffix| suffix.is_empty() || suffix.starts_with('_')),
                "{} uses another item's modifier {}",
                item.key,
                effect.key
            );
            if let Some(existing) = owners.insert(effect.id.0, item.key) {
                assert_eq!(existing, item.key, "multiple owners of {}", effect.key);
            }
        }
    }
}

#[test]
fn wave1_neutral_artifact_effects_use_shipped_modifier_keys() {
    use dotaoss_proto::EffectId;

    for (id, key) in [
        (EffectId::CEREMONIAL_ROBE, "modifier_ceremonial_robe_aura"),
        (
            EffectId::METAMORPHIC_MANDIBLE,
            "modifier_metamorphic_mandible_active",
        ),
        (EffectId::GUNGIR_DEBUFF, "modifier_gungnir_debuff"),
    ] {
        assert_eq!(crate::effect_def(id).unwrap().key, key);
    }
}

#[test]
fn retargeting_refreshes_legacy_point_or_unit_metadata() {
    use dotaoss_proto::{AbilityId, Aim, HeroUpgrades};

    // The level-25 talent makes Cold Feet a point-or-unit spell.
    let base = crate::ability_def(AbilityId::COLD_FEET).unwrap();
    let hybrid = crate::effective_targeting(base, HeroUpgrades::default(), false, |key| {
        key == "special_bonus_unique_ancient_apparition_1"
    });
    assert!(hybrid.point_or_unit);
    let unit_only = hybrid.with_aim(Aim::Unit);
    assert_eq!(unit_only.point_or_unit, unit_only.point_or_unit());
}

#[test]
fn script_constructor_keeps_autocast_metadata_in_sync() {
    use dotaoss_proto::AbilityId;

    let def = crate::ability_from_data(
        AbilityId::NIGHTMARE,
        &crate::heroes::bane::data::BANE_NIGHTMARE,
    );
    assert!(def.alt_cast());
    assert_eq!(def.alt_cast, def.alt_cast());
}

#[test]
fn scepter_eclipse_accepts_ground_and_unit_targets() {
    use dotaoss_proto::{AbilityId, EntityId, HeroUpgrades, Target, Vec2};

    let base = crate::ability_def(AbilityId::ECLIPSE).unwrap();
    let scepter = HeroUpgrades {
        scepter_blessing: true,
        ..HeroUpgrades::default()
    };
    let upgraded = crate::effective_targeting(base, scepter, false, |_| false);
    assert!(crate::ability_aimed_right(
        &upgraded,
        &Target::Pos(Vec2::ZERO)
    ));
    assert!(crate::ability_aimed_right(
        &upgraded,
        &Target::Unit(EntityId::new(1, 1))
    ));
    assert!(!crate::ability_aimed_right(&upgraded, &Target::None));
}

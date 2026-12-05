//! Native class facing semantics measured from replay entity state, shared with the client.

use bota_proto::UnitKind;

/// Byte-identical source mirrored in bota_core and gemdota_client; included in rule identity.
pub const UNIT_FACING_SOURCE: &str = include_str!("../data/unit_facing.tsv");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClassFacing {
    pub class: UnitFacingClass,
    pub kind: UnitKind,
    pub kind_default: bool,
    pub native_class: &'static str,
    pub base_class: &'static str,
    pub map_class: Option<&'static str>,
    pub turns_to_target: bool,
    pub attack_requires_facing: bool,
    pub evidence: &'static str,
}

include!("facing_policy_data.rs");

/// Whether a class begins its swing before it has come round to its target and turns on while
/// the attack winds up, as Dota's Serpent Wards do (their launch never waits for the turn).
#[must_use]
pub const fn swings_while_turning(class: UnitFacingClass) -> bool {
    matches!(class, UnitFacingClass::SerpentWard)
}

/// A subtype selects its native class; otherwise only an explicit kind default applies.
#[must_use]
pub const fn unit_facing_policy(
    kind: UnitKind,
    subtype: Option<UnitFacingClass>,
) -> Option<&'static ClassFacing> {
    if let Some(class) = subtype {
        return Some(&UNIT_FACING_CLASSES[class as usize]);
    }
    let mut index = 0;
    while index < UNIT_FACING_CLASSES.len() {
        let row = &UNIT_FACING_CLASSES[index];
        if row.kind_default && row.kind as usize == kind as usize {
            return Some(row);
        }
        index += 1;
    }
    None
}

#[must_use]
pub fn facing_by_map_class(class: &str) -> Option<&'static ClassFacing> {
    UNIT_FACING_CLASSES
        .iter()
        .find(|row| row.map_class == Some(class))
}

#[must_use]
pub fn facing_by_native_class(class: &str) -> Option<&'static ClassFacing> {
    UNIT_FACING_CLASSES
        .iter()
        .find(|row| row.native_class == class)
}

/// Several units can share one native BaseClass; return all matching semantics.
pub fn facing_by_base_class(class: &str) -> impl Iterator<Item = &'static ClassFacing> + '_ {
    UNIT_FACING_CLASSES
        .iter()
        .filter(move |row| row.base_class == class)
}

/// Source map entity class for a semantic unit kind, including rotating map objectives.
#[must_use]
pub const fn map_class(kind: UnitKind) -> Option<&'static str> {
    match unit_facing_policy(kind, None) {
        Some(row) => row.map_class,
        None => None,
    }
}

//! Native class facing evidence table generated from `data/unit_facing.tsv`.

use dotaoss_proto::UnitKind;

/// Byte-identical source mirrored in `dotaoss_data`; included in `DATA_ID` and `BUILD_ID`.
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

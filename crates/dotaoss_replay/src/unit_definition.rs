//! Body catalogue selection for a received observation.
use dotaoss_core::{MapDef, UnitDef, UnitIdentity};
use dotaoss_proto::UnitView;
/// The catalogue body underlying a received unit, before temporary stat changes.
pub fn unit_definition(map: &MapDef, unit: &UnitView) -> Option<&'static UnitDef> {
    dotaoss_core::unit_definition(
        map,
        UnitIdentity {
            kind: unit.kind,
            hero: unit.hero,
            neutral: unit.neutral_creep,
            team: unit.team,
            pos: unit.pos,
        },
    )
}

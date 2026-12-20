use dotaoss_core::{MapDef, ResolvedTemplate, UnitDef};
use dotaoss_proto::{Team, UnitTemplateId, Vec2};

/// Which kind of unit an entity is, paired with its pre-resolved wire template ID.
/// Points into the static unit table, never a copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Def(pub &'static UnitDef, pub(crate) ResolvedTemplate);

impl Def {
    /// Wraps `unit` with its pre-resolved template ID (without map position).
    #[must_use]
    pub fn new(unit: &'static UnitDef) -> Self {
        Self(unit, ResolvedTemplate::of_def(unit))
    }

    /// Wraps `unit` placed at `pos` on `map` for `team`, pre-resolving tower and barracks
    /// template IDs once at spawn.
    #[must_use]
    pub fn placed(map: &MapDef, unit: &'static UnitDef, team: Team, pos: Vec2) -> Self {
        Self(unit, ResolvedTemplate::of_placed(map, unit, team, pos))
    }

    /// Resolves the wire [`UnitTemplateId`] in O(1) from the pre-resolved template.
    #[inline]
    #[must_use]
    pub fn template(self, map: &MapDef, team: Team, pos: Vec2) -> Option<UnitTemplateId> {
        let resolved = self.1.resolve(map, self.0, team, pos);
        #[cfg(debug_assertions)]
        {
            let expected = dotaoss_core::unit_template(map, self.0, team, pos);
            debug_assert_eq!(resolved, expected, "pre-resolved UnitTemplateId diverged");
        }
        resolved
    }
}

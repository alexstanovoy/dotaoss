//! Engine unit identifiers; hero, neutral, structure, and summon identifiers come from core
//! registries and projected unit templates.

use crate::state::State;
use dotaoss_proto::{EntityId, Team, UnitKind};

// The lane rows describe the npc_units naming families, including siege's different prefix.
const LANE_UNITS: &[(UnitKind, &str, bool)] = &[
    (UnitKind::CreepMelee, "melee", true),
    (UnitKind::CreepFlagbearer, "flagbearer", true),
    (UnitKind::CreepRanged, "ranged", true),
    (UnitKind::CreepSiege, "siege", false),
];

pub(super) fn key(state: &State, id: EntityId) -> Option<String> {
    if state.base_thinker(id).is_some() {
        return Some("npc_dota_thinker".to_owned());
    }
    if let Some(hero) = state.hero(id).and_then(dotaoss_core::hero_def) {
        return Some(hero.key.to_owned());
    }
    let unit = state.unit(id)?;
    if let Some(&(_, suffix, creep_prefix)) =
        LANE_UNITS.iter().find(|&&(kind, _, _)| kind == unit.kind)
    {
        let faction = match unit.template.and_then(|template| template.key()) {
            Some(key) if key.contains("goodguys") => "goodguys",
            Some(key) if key.contains("badguys") => "badguys",
            _ => match unit.team {
                Team::Radiant => "goodguys",
                Team::Dire => "badguys",
                Team::Neutral | Team::Demo => return None,
            },
        };
        let upgrade = match unit.creep_tier {
            Some(dotaoss_proto::CreepTier::Super) => "_upgraded",
            Some(dotaoss_proto::CreepTier::Mega) => "_upgraded_mega",
            _ => "",
        };
        return Some(format!(
            "npc_dota_{}{faction}_{suffix}{upgrade}",
            if creep_prefix { "creep_" } else { "" }
        ));
    }
    if let Some(key) = unit.template.and_then(|template| template.key()) {
        return Some(key.to_owned());
    }
    match unit.kind {
        UnitKind::Ward => return Some("npc_dota_observer_wards".to_owned()),
        UnitKind::WardSentry => return Some("npc_dota_sentry_wards".to_owned()),
        _ => {}
    }
    if let Some(neutral) = unit.neutral_creep {
        return Some(
            dotaoss_core::NEUTRALS
                .get(usize::from(neutral.0))?
                .unit
                .to_owned(),
        );
    }
    dotaoss_core::kind_def(unit.kind).npc.map(str::to_owned)
}

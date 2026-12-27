//! Engine unit identifiers; hero and neutral identifiers come from core registries.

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
    if let Some(neutral) = unit.neutral_creep {
        return Some(
            dotaoss_core::NEUTRALS
                .get(usize::from(neutral.0))?
                .unit
                .to_owned(),
        );
    }
    if let Some(npc) = dotaoss_core::kind_def(unit.kind).npc {
        return Some(npc.to_owned());
    }
    match unit.kind {
        UnitKind::Ward => return Some("npc_dota_observer_wards".to_owned()),
        UnitKind::WardSentry => return Some("npc_dota_sentry_wards".to_owned()),
        _ => {}
    }
    let faction = match unit.template.and_then(|template| template.key()) {
        Some(key) if key.contains("goodguys") => "goodguys",
        Some(key) if key.contains("badguys") => "badguys",
        _ => match unit.team {
            Team::Radiant => "goodguys",
            Team::Dire => "badguys",
            Team::Neutral | Team::Demo => return None,
        },
    };
    if let Some(&(_, suffix, creep_prefix)) =
        LANE_UNITS.iter().find(|&&(kind, _, _)| kind == unit.kind)
    {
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
    let map = state.snapshot.as_ref()?.map;
    match unit.kind {
        UnitKind::Tower => {
            let towers = if unit.team == Team::Radiant {
                map.radiant_towers
            } else {
                map.dire_towers
            };
            let &(lane, tier, _) = towers
                .iter()
                .find(|&&(_, _, position)| position == unit.pos)?;
            Some(if tier == 4 {
                format!("npc_dota_{faction}_tower4")
            } else {
                format!("npc_dota_{faction}_tower{tier}_{}", lane_name(lane)?)
            })
        }
        UnitKind::Barracks => {
            let barracks = map.barracks[usize::from(unit.team == Team::Dire)];
            let &(lane, ranged, _) = barracks
                .iter()
                .find(|&&(_, _, position)| position == unit.pos)?;
            Some(format!(
                "npc_dota_{faction}_{}_rax_{}",
                if ranged { "range" } else { "melee" },
                lane_name(lane)?
            ))
        }
        UnitKind::Ancient => Some(format!("npc_dota_{faction}_fort")),
        UnitKind::Fountain => Some(format!("npc_dota_{faction}_healers")),
        UnitKind::Filler => Some(format!("npc_dota_{faction}_fillers")),
        _ => None,
    }
}

fn lane_name(lane: u8) -> Option<&'static str> {
    match lane {
        dotaoss_core::rules::LANE_TOP => Some("top"),
        dotaoss_core::rules::LANE_MID => Some("mid"),
        dotaoss_core::rules::LANE_BOT => Some("bot"),
        _ => None,
    }
}

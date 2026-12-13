//! Which unit of Dota's a body is: the key of the wire's unit registry its definition stands for.

use dotaoss_proto::{Team, UnitTemplateId, Vec2};

use crate::{MapDef, Template, UnitDef};

/// Lane towers of each side by tier less one, then lane (mid, top, bottom, as the map's lane
/// indices run), as Dota names them. The fourth tier has no lane in its name.
const TOWER_KEYS: [[[&str; 3]; 3]; 2] = [
    [
        [
            "npc_dota_goodguys_tower1_mid",
            "npc_dota_goodguys_tower1_top",
            "npc_dota_goodguys_tower1_bot",
        ],
        [
            "npc_dota_goodguys_tower2_mid",
            "npc_dota_goodguys_tower2_top",
            "npc_dota_goodguys_tower2_bot",
        ],
        [
            "npc_dota_goodguys_tower3_mid",
            "npc_dota_goodguys_tower3_top",
            "npc_dota_goodguys_tower3_bot",
        ],
    ],
    [
        [
            "npc_dota_badguys_tower1_mid",
            "npc_dota_badguys_tower1_top",
            "npc_dota_badguys_tower1_bot",
        ],
        [
            "npc_dota_badguys_tower2_mid",
            "npc_dota_badguys_tower2_top",
            "npc_dota_badguys_tower2_bot",
        ],
        [
            "npc_dota_badguys_tower3_mid",
            "npc_dota_badguys_tower3_top",
            "npc_dota_badguys_tower3_bot",
        ],
    ],
];

/// Barracks of each side by melee then ranged, then lane (mid, top, bottom).
const BARRACKS_KEYS: [[[&str; 3]; 2]; 2] = [
    [
        [
            "npc_dota_goodguys_melee_rax_mid",
            "npc_dota_goodguys_melee_rax_top",
            "npc_dota_goodguys_melee_rax_bot",
        ],
        [
            "npc_dota_goodguys_range_rax_mid",
            "npc_dota_goodguys_range_rax_top",
            "npc_dota_goodguys_range_rax_bot",
        ],
    ],
    [
        [
            "npc_dota_badguys_melee_rax_mid",
            "npc_dota_badguys_melee_rax_top",
            "npc_dota_badguys_melee_rax_bot",
        ],
        [
            "npc_dota_badguys_range_rax_mid",
            "npc_dota_badguys_range_rax_top",
            "npc_dota_badguys_range_rax_bot",
        ],
    ],
];

/// The fourth tier's towers, which stand beside the Ancient and carry no lane.
const FOURTH_TIER_KEYS: [&str; 2] = ["npc_dota_goodguys_tower4", "npc_dota_badguys_tower4"];

const fn side_index(team: Team) -> Option<usize> {
    match team {
        Team::Radiant => Some(0),
        Team::Dire => Some(1),
        Team::Neutral | Team::Demo => None,
    }
}

/// Dota's name of the lane tower of `tier` (one to four) in a lane (map lane index), if the side
/// has one.
#[must_use]
pub fn tower_key(team: Team, lane: u8, tier: u8) -> Option<&'static str> {
    let side = side_index(team)?;
    match tier {
        1..=3 => TOWER_KEYS[side][usize::from(tier - 1)]
            .get(usize::from(lane))
            .copied(),
        4 => Some(FOURTH_TIER_KEYS[side]),
        _ => None,
    }
}

/// Dota's name of the barracks of a lane (map lane index), if the side has one.
#[must_use]
pub fn barracks_key(team: Team, lane: u8, ranged: bool) -> Option<&'static str> {
    BARRACKS_KEYS[side_index(team)?][usize::from(ranged)]
        .get(usize::from(lane))
        .copied()
}

/// The key of the unit a definition stands for on a side, when no place on the map is needed to
/// tell: absent for a tower or a barracks, and for a definition that stands for no unit.
#[must_use]
pub fn template_key(def: &UnitDef, team: Team) -> Option<&'static str> {
    match def.template {
        Template::Unit(key) => Some(key),
        Template::Sided(radiant, dire) => Some([radiant, dire][side_index(team)?]),
        Template::None | Template::Tower | Template::Barracks => None,
    }
}

/// The key of the unit a body of a definition is, as Dota names it, standing at `pos` on `map`.
#[must_use]
pub fn unit_template_key(
    map: &MapDef,
    def: &UnitDef,
    team: Team,
    pos: Vec2,
) -> Option<&'static str> {
    match def.template {
        Template::Tower => {
            let towers = match team {
                Team::Radiant => map.radiant_towers,
                Team::Dire => map.dire_towers,
                Team::Neutral | Team::Demo => return None,
            };
            let &(lane, tier, _) = towers.iter().find(|&&(_, _, at)| at == pos)?;
            tower_key(team, lane, tier)
        }
        Template::Barracks => {
            let barracks = match team {
                Team::Radiant => map.barracks[0],
                Team::Dire => map.barracks[1],
                Team::Neutral | Team::Demo => return None,
            };
            let &(lane, ranged, _) = barracks.iter().find(|&&(_, _, at)| at == pos)?;
            barracks_key(team, lane, ranged)
        }
        _ => template_key(def, team),
    }
}

/// The template of a body of a definition at `pos` on `map`: absent for a body that stands for no
/// unit of Dota's.
///
/// # Panics
///
/// When the definition names a unit the registry does not have: a template is written beside the
/// registry that holds it, and a mismatch is a mistake in the source.
#[must_use]
pub fn unit_template(map: &MapDef, def: &UnitDef, team: Team, pos: Vec2) -> Option<UnitTemplateId> {
    let key = unit_template_key(map, def, team, pos)?;
    Some(
        UnitTemplateId::of_key(key)
            .unwrap_or_else(|| panic!("the unit registry has no template {key}")),
    )
}

//! Which unit of Dota's a body is: the key of the wire's unit registry its definition stands for.

use std::sync::OnceLock;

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

fn resolve_key(key: &str) -> UnitTemplateId {
    UnitTemplateId::of_key(key)
        .unwrap_or_else(|| panic!("the unit registry has no template {key}"))
}

fn tower_templates() -> &'static ([[[UnitTemplateId; 3]; 3]; 2], [UnitTemplateId; 2]) {
    static CACHE: OnceLock<([[[UnitTemplateId; 3]; 3]; 2], [UnitTemplateId; 2])> = OnceLock::new();
    CACHE.get_or_init(|| {
        let lanes = std::array::from_fn(|side| {
            std::array::from_fn(|tier| {
                std::array::from_fn(|lane| resolve_key(TOWER_KEYS[side][tier][lane]))
            })
        });
        let fourth = std::array::from_fn(|side| resolve_key(FOURTH_TIER_KEYS[side]));
        (lanes, fourth)
    })
}

fn barracks_templates() -> &'static [[[UnitTemplateId; 3]; 2]; 2] {
    static CACHE: OnceLock<[[[UnitTemplateId; 3]; 2]; 2]> = OnceLock::new();
    CACHE.get_or_init(|| {
        std::array::from_fn(|side| {
            std::array::from_fn(|ranged| {
                std::array::from_fn(|lane| resolve_key(BARRACKS_KEYS[side][ranged][lane]))
            })
        })
    })
}

/// Pre-resolved [`UnitTemplateId`] form of a [`UnitDef::template`], avoiding per-tick string
/// binary searches in [`UnitTemplateId::from_key`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResolvedTemplate {
    /// Definition carries no wire unit template.
    None,
    /// Fixed template independent of team or map position.
    Fixed(UnitTemplateId),
    /// Radiant / Dire sided template pair.
    Sided(UnitTemplateId, UnitTemplateId),
    /// Map-placed tower or barracks resolved at spawn for `team`.
    Placed {
        team: Team,
        id: Option<UnitTemplateId>,
    },
    /// Tower or barracks whose position was not known when constructed.
    PositionDependent,
}

impl ResolvedTemplate {
    /// Pre-resolves `def.template` without a map position.
    #[must_use]
    pub fn of_def(def: &UnitDef) -> Self {
        match def.template {
            Template::None => Self::None,
            Template::Unit(key) => Self::Fixed(resolve_key(key)),
            Template::Sided(radiant, dire) => Self::Sided(resolve_key(radiant), resolve_key(dire)),
            Template::Tower | Template::Barracks => Self::PositionDependent,
        }
    }

    /// Pre-resolves `def.template` at spawn time, including map-placed towers and barracks.
    #[must_use]
    pub fn of_placed(map: &MapDef, def: &UnitDef, team: Team, pos: Vec2) -> Self {
        match def.template {
            Template::None => Self::None,
            Template::Unit(key) => Self::Fixed(resolve_key(key)),
            Template::Sided(radiant, dire) => Self::Sided(resolve_key(radiant), resolve_key(dire)),
            Template::Tower | Template::Barracks => Self::Placed {
                team,
                id: unit_template(map, def, team, pos),
            },
        }
    }

    /// Resolves the wire [`UnitTemplateId`] in O(1) without string lookups.
    #[inline]
    #[must_use]
    pub fn resolve(
        self,
        map: &MapDef,
        def: &UnitDef,
        team: Team,
        pos: Vec2,
    ) -> Option<UnitTemplateId> {
        match self {
            Self::None => None,
            Self::Fixed(id) => Some(id),
            Self::Sided(radiant, dire) => match team {
                Team::Radiant => Some(radiant),
                Team::Dire => Some(dire),
                Team::Neutral | Team::Demo => None,
            },
            Self::Placed {
                team: placed_team,
                id,
            } if team == placed_team => id,
            Self::Placed { .. } | Self::PositionDependent => unit_template(map, def, team, pos),
        }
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
    match def.template {
        Template::Tower => {
            let side = side_index(team)?;
            let towers = if side == 0 {
                map.radiant_towers
            } else {
                map.dire_towers
            };
            let &(lane, tier, _) = towers.iter().find(|&&(_, _, at)| at == pos)?;
            let (lanes, fourth) = tower_templates();
            match tier {
                1..=3 => lanes[side][usize::from(tier - 1)]
                    .get(usize::from(lane))
                    .copied(),
                4 => Some(fourth[side]),
                _ => None,
            }
        }
        Template::Barracks => {
            let side = side_index(team)?;
            let &(lane, ranged, _) = map.barracks[side].iter().find(|&&(_, _, at)| at == pos)?;
            barracks_templates()[side][usize::from(ranged)]
                .get(usize::from(lane))
                .copied()
        }
        _ => {
            let key = template_key(def, team)?;
            Some(resolve_key(key))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolved_template_matches_unit_template_across_kinds() {
        let map = crate::map_of(crate::DOTA_ID);
        // Sided lane creep
        let creep = ResolvedTemplate::of_def(&crate::MELEE_CREEP);
        for team in [Team::Radiant, Team::Dire, Team::Neutral] {
            assert_eq!(
                creep.resolve(map, &crate::MELEE_CREEP, team, Vec2::ZERO),
                unit_template(map, &crate::MELEE_CREEP, team, Vec2::ZERO)
            );
        }
        // Fixed hero
        let sf = crate::hero_def(dotaoss_proto::HeroId::SHADOW_FIEND)
            .expect("shadow fiend")
            .unit;
        let sf_resolved = ResolvedTemplate::of_def(sf);
        assert_eq!(
            sf_resolved.resolve(map, sf, Team::Radiant, Vec2::ZERO),
            unit_template(map, sf, Team::Radiant, Vec2::ZERO)
        );
        // Map-placed towers and barracks
        for &(lane, tier, pos) in map.radiant_towers {
            let _ = lane;
            let def = crate::tower_def(tier);
            let placed = ResolvedTemplate::of_placed(map, def, Team::Radiant, pos);
            assert_eq!(
                placed.resolve(map, def, Team::Radiant, pos),
                unit_template(map, def, Team::Radiant, pos)
            );
            assert!(placed.resolve(map, def, Team::Radiant, pos).is_some());
        }
        for &(_lane, ranged, pos) in map.barracks[0] {
            let def = if ranged {
                &crate::BARRACKS_RANGED
            } else {
                &crate::BARRACKS_MELEE
            };
            let placed = ResolvedTemplate::of_placed(map, def, Team::Radiant, pos);
            assert_eq!(
                placed.resolve(map, def, Team::Radiant, pos),
                unit_template(map, def, Team::Radiant, pos)
            );
            assert!(placed.resolve(map, def, Team::Radiant, pos).is_some());
        }
    }
}

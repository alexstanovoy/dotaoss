//! Dota map static geometry (`dotaoss_core::map`), opaque fog-blocker cells,
//! `MatchInfo` construction, and structure spatial classification.

use std::sync::OnceLock;

use dotaoss_core::map::{TRM_TO_MAP_TREE, Terrain};
use dotaoss_core::vision::SightMap;
use dotaoss_core::{MapDef, rules};
use dotaoss_proto::{MatchInfo, Pick, RulePreset, Team, TickMode, UnitKind, Vec2};

/// Decoded static terrain, forest, and opaque fog-blocker cells of the Dota map for the single
/// supported Dota build ([`crate::SUPPORTED_BUILD_NUM`]).
pub(crate) struct DotaMapData {
    pub terrain: Terrain,
    pub sight_map: SightMap,
    pub trees: Vec<Vec2>,
    #[cfg_attr(
        not(test),
        allow(dead_code, reason = "verified by map_data unit tests")
    )]
    pub opaque_cells: Vec<(u16, u16)>,
    /// The index in `trees` of each tree by the number Dota gives it: its bit in
    /// `m_bWorldTreeState` and the target of a `CAST_TARGET_TREE` order.
    tree_numbers: Vec<u16>,
}

impl DotaMapData {
    /// Returns the static map data if `header_build` matches [`crate::SUPPORTED_BUILD_NUM`], or
    /// `None` for any other build.
    pub(crate) fn of_build(header_build: i32) -> Option<&'static Self> {
        (header_build == crate::SUPPORTED_BUILD_NUM).then(Self::latest)
    }

    /// The map `dotaoss_core` embeds for the single supported Dota build.
    pub(crate) fn latest() -> &'static Self {
        static LATEST: OnceLock<DotaMapData> = OnceLock::new();
        LATEST.get_or_init(|| Self::new(latest_terrain().clone(), TRM_TO_MAP_TREE.to_vec()))
    }

    fn new(terrain: Terrain, tree_numbers: Vec<u16>) -> Self {
        let sight_map =
            SightMap::from_terrain(dotaoss_core::DOTA_ID, RulePreset::Default, &terrain)
                .expect("the dota map has a sight map over any ground");
        let trees = terrain.tree_positions();
        assert_eq!(trees.len(), tree_numbers.len());
        Self {
            sight_map,
            trees,
            opaque_cells: terrain.fow_wall_cells(),
            tree_numbers,
            terrain,
        }
    }

    pub(crate) fn ground_tier(&self, pos: Vec2) -> u8 {
        self.terrain.tier(pos)
    }

    pub(crate) fn in_water(&self, pos: Vec2) -> bool {
        self.terrain.water(pos)
    }

    /// How many trees Dota numbers. A tree planted during the match is numbered from here on by its entity.
    pub(crate) fn tree_count(&self) -> usize {
        self.tree_numbers.len()
    }

    /// The index in [`MatchInfo::trees`] of the tree Dota numbers `number`.
    pub(crate) fn tree_index(&self, number: usize) -> Option<u32> {
        self.tree_numbers.get(number).map(|&index| u32::from(index))
    }

    /// Where the tree Dota numbers `number` stands.
    pub(crate) fn tree_position(&self, number: usize) -> Option<Vec2> {
        self.trees.get(self.tree_index(number)? as usize).copied()
    }
}

fn latest_terrain() -> &'static Terrain {
    Terrain::of(dotaoss_core::DOTA_ID).expect("embedded dota terrain is registered")
}

/// Constructs a valid [`MatchInfo`] for the full 5v5 Dota map (`DOTA_ID`).
pub(crate) fn build_match_info(match_id: u64, picks: Vec<Pick>) -> MatchInfo {
    let map: &MapDef = dotaoss_core::map_of(dotaoss_core::DOTA_ID);
    let rules = dotaoss_core::default_rules(map);
    MatchInfo {
        match_id,
        map: dotaoss_core::DOTA_ID,
        map_edition: dotaoss_proto::MapEdition::From7023,
        tick_rate: rules::TICKS_PER_SECOND as u16,
        mode: TickMode::Realtime,
        picks,
        cheats: false,
        catalogue: dotaoss_core::Catalogue::FULL.items(),
        neutral_items: true,
        rules,
    }
}

/// Spatial classification of a destroyed structure for [`dotaoss_proto::EventKind::StructureDestroyed`].
pub(crate) fn classify_structure(
    team: Team,
    kind: UnitKind,
    pos: Vec2,
) -> (Option<u8>, Option<u8>, Option<bool>) {
    let map = dotaoss_core::map_of(dotaoss_core::DOTA_ID);
    let side = match team {
        Team::Radiant => 0,
        Team::Dire => 1,
        Team::Neutral | Team::Demo => return (None, None, None),
    };
    match kind {
        UnitKind::Tower => {
            let towers = if side == 0 {
                map.radiant_towers
            } else {
                map.dire_towers
            };
            towers
                .iter()
                .min_by_key(|&&(_, _, tpos)| dist_sq(pos, tpos))
                .map_or((None, None, None), |&(lane, tier, _)| {
                    (Some(lane), Some(tier), None)
                })
        }
        UnitKind::Barracks => map.barracks[side]
            .iter()
            .min_by_key(|&&(_, _, bpos)| dist_sq(pos, bpos))
            .map_or((None, None, None), |&(lane, ranged, _)| {
                (Some(lane), None, Some(ranged))
            }),
        _ => (None, None, None),
    }
}

#[inline]
fn dist_sq(a: Vec2, b: Vec2) -> u128 {
    let dx = (i128::from(a.x.raw) - i128::from(b.x.raw)).unsigned_abs();
    let dy = (i128::from(a.y.raw) - i128::from(b.y.raw)).unsigned_abs();
    dx * dx + dy * dy
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(data: &DotaMapData, number: usize) -> Option<(i32, i32)> {
        data.tree_position(number)
            .map(|at| (at.x.to_int(), at.y.to_int()))
    }

    #[test]
    fn supported_build_loads_the_current_dota_map_and_trees() {
        let map = DotaMapData::of_build(crate::SUPPORTED_BUILD_NUM).expect("supported build");
        assert_eq!(map.tree_count(), 2_405);
        assert_eq!(at(map, 132), Some((16_448, 13_888)));
        assert_eq!(at(map, 2_405), None);
    }

    #[test]
    fn supported_map_numbers_each_of_its_trees_once() {
        let map = DotaMapData::of_build(crate::SUPPORTED_BUILD_NUM).expect("supported build");
        let mut indices: Vec<_> = (0..map.tree_count())
            .map(|number| map.tree_index(number).expect("a tree of the map") as usize)
            .collect();
        indices.sort_unstable();
        assert!(indices.into_iter().eq(0..map.trees.len()));
        assert!(!map.opaque_cells.is_empty());
    }

    #[test]
    fn supported_map_ground_agrees_with_its_run_lengths() {
        let map = DotaMapData::of_build(crate::SUPPORTED_BUILD_NUM).expect("supported build");
        let unpacked: Vec<u8> = map
            .terrain
            .terrain_rle
            .iter()
            .flat_map(|&(run, cell)| std::iter::repeat_n(cell, usize::from(run)))
            .collect();
        assert!(unpacked == *map.terrain.cells);
    }

    #[test]
    fn unsupported_builds_are_refused() {
        let legacy_previous_build = crate::SUPPORTED_BUILD_NUM - 14;
        for build in [
            0,
            10_939,
            legacy_previous_build - 1,
            legacy_previous_build,
            legacy_previous_build + 1,
            crate::SUPPORTED_BUILD_NUM - 1,
            crate::SUPPORTED_BUILD_NUM + 1,
        ] {
            assert!(DotaMapData::of_build(build).is_none(), "{build}");
        }
    }
}

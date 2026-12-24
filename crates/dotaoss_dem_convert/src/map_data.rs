//! Dota map static geometry (`dotaoss_core::map`), opaque fog-blocker cells,
//! `MatchInfo` construction, and structure spatial classification.

mod earlier_map;

use std::sync::OnceLock;

use dotaoss_core::map::{TERRAIN_CELLS, Terrain};
use dotaoss_core::vision::SightMap;
use dotaoss_core::{MapDef, rules};
use dotaoss_proto::{MatchInfo, Pick, RulePreset, ShopZoneView, Team, TickMode, UnitKind, Vec2};

use crate::tree_crosswalk::TRM_TO_MAP_TREE;

/// The number replay headers carry (`CDemoFileHeader::build_num`) for the builds of Dota 7.42a up to 6999.
const HEADER_OF_EARLIER_BUILDS: i32 = 10_982;
/// The number they carry for the builds from 7023 on.
const HEADER_OF_LATER_BUILDS: i32 = 10_996;

/// Decoded static terrain, forest, and opaque fog-blocker cells of the Dota map, as one span of
/// its builds had them.
pub(crate) struct DotaMapData {
    pub terrain: Terrain,
    pub sight_map: SightMap,
    pub trees: Vec<Vec2>,
    pub opaque_cells: Vec<(u16, u16)>,
    /// The index in `trees` of each tree by the number Dota gives it: its bit in
    /// `m_bWorldTreeState` and the target of a `CAST_TARGET_TREE` order.
    tree_numbers: Vec<u16>,
}

impl DotaMapData {
    /// The map of the builds whose replays carry `header_build`, or `None` for builds whose map is not known.
    pub(crate) fn of_build(header_build: i32) -> Option<&'static Self> {
        static EARLIER: OnceLock<DotaMapData> = OnceLock::new();
        match header_build {
            HEADER_OF_EARLIER_BUILDS => Some(EARLIER.get_or_init(Self::earlier)),
            HEADER_OF_LATER_BUILDS => Some(Self::latest()),
            _ => None,
        }
    }

    /// The map `dotaoss_core` has too.
    pub(crate) fn latest() -> &'static Self {
        static LATEST: OnceLock<DotaMapData> = OnceLock::new();
        LATEST.get_or_init(|| Self::new(latest_terrain().clone(), TRM_TO_MAP_TREE.to_vec()))
    }

    fn earlier() -> Self {
        let mut terrain = latest_terrain().clone();
        let mut trees: Vec<(i16, i16)> = (0u16..)
            .zip(TRM_TO_MAP_TREE)
            .filter(|(number, _)| !earlier_map::TREES_OF_NOW.contains(number))
            .map(|(_, index)| terrain.trees[usize::from(index)])
            .collect();
        for &(number, at) in earlier_map::TREES_OF_THEN {
            trees.insert(usize::from(number), at);
        }
        for &(first, count, cell) in earlier_map::GROUND {
            let first = first as usize;
            terrain.cells[first..first + usize::from(count)].fill(cell);
        }
        terrain.terrain_rle = run_lengths(&terrain.cells);
        terrain.fow_blockers[earlier_map::WALL_INDEX] = earlier_map::WALL.into();
        let numbers = (0u16..).take(trees.len()).collect();
        terrain.trees = trees.into_boxed_slice();
        Self::new(terrain, numbers)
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

fn run_lengths(cells: &[u8]) -> Box<[(u16, u8)]> {
    cells
        .chunk_by(|a, b| a == b)
        .flat_map(|run| run.chunks(usize::from(u16::MAX)))
        .map(|run| (run.len() as u16, run[0]))
        .collect()
}

/// Constructs a valid [`MatchInfo`] for the full 5v5 Dota map (`DOTA_ID`).
pub(crate) fn build_match_info(match_id: u64, picks: Vec<Pick>, data: &DotaMapData) -> MatchInfo {
    let map: &MapDef = dotaoss_core::map_of(dotaoss_core::DOTA_ID);
    let rules = dotaoss_core::default_rules(map);
    let catalogue = dotaoss_core::Catalogue::FULL.items();
    let shop = dotaoss_core::shop_entries(dotaoss_core::Catalogue::FULL);
    let secret_shops: Vec<ShopZoneView> = map.secret_shops.iter().map(|s| s.view()).collect();
    MatchInfo {
        match_id,
        map: dotaoss_core::DOTA_ID,
        tick_rate: rules::TICKS_PER_SECOND as u16,
        trees: data.trees.clone(),
        terrain_cells: TERRAIN_CELLS as u32,
        terrain_rle: data.terrain.terrain_rle.to_vec(),
        opaque_cells: data.opaque_cells.clone(),
        mode: TickMode::Realtime,
        picks,
        shop,
        fountains: map.fountains,
        cheats: false,
        catalogue,
        secret_shops,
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
    fn trees_of_builds_before_the_forest_changed_keep_the_numbers_they_had() {
        let earlier = DotaMapData::of_build(10_982).expect("known build");
        let later = DotaMapData::of_build(10_996).expect("known build");
        assert_eq!((earlier.tree_count(), later.tree_count()), (2_394, 2_405));
        assert_eq!(at(earlier, 131), at(later, 131));
        assert_eq!(at(earlier, 132), Some((16_448, 13_952)));
        assert_eq!(at(later, 132), Some((16_448, 13_888)));
        assert_eq!(at(earlier, 941), Some((14_848, 6_784)));
        assert_eq!(at(earlier, 1_683), Some((10_816, 11_328)));
        assert_eq!(at(earlier, 2_055), Some((16_512, 14_656)));
        assert_eq!(at(earlier, 2_393), Some((9_728, 17_920)));
        assert_eq!(at(earlier, 2_394), None);
        assert_eq!(at(later, 2_405), None);
    }

    #[test]
    fn every_known_map_numbers_each_of_its_trees_once() {
        for build in [10_982, 10_996] {
            let map = DotaMapData::of_build(build).expect("known build");
            let mut indices: Vec<_> = (0..map.tree_count())
                .map(|number| map.tree_index(number).expect("a tree of the map") as usize)
                .collect();
            indices.sort_unstable();
            assert!(indices.into_iter().eq(0..map.trees.len()), "{build}");
            assert!(!map.opaque_cells.is_empty());
        }
    }

    #[test]
    fn the_ground_of_every_known_map_agrees_with_its_run_lengths() {
        for build in [10_982, 10_996] {
            let map = DotaMapData::of_build(build).expect("known build");
            let unpacked: Vec<u8> = map
                .terrain
                .terrain_rle
                .iter()
                .flat_map(|&(run, cell)| std::iter::repeat_n(cell, usize::from(run)))
                .collect();
            assert!(unpacked == *map.terrain.cells, "{build}");
        }
    }

    #[test]
    fn the_map_of_an_unknown_build_is_not_guessed() {
        for build in [0, 10_939, 10_981, 10_983, 10_995, 10_997] {
            assert!(DotaMapData::of_build(build).is_none(), "{build}");
        }
    }
}

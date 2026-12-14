//! Dota map static geometry (`dotaoss_core::map`), opaque fog-blocker cells,
//! `MatchInfo` construction, and structure spatial classification.

use std::sync::OnceLock;

use dotaoss_core::map::{TERRAIN_CELLS, Terrain};
use dotaoss_core::{MapDef, SightBlock, rules};
use dotaoss_proto::{MatchInfo, Pick, ShopZoneView, Team, TickMode, UnitKind, Vec2};

use crate::tree_crosswalk::{TRM_TO_BMAP_TREE, WORLD_TREE_COUNT};

/// Decoded static terrain, forest, and opaque fog-blocker cells of the Dota map.
pub(crate) struct DotaMapData {
    pub terrain: &'static Terrain,
    pub trees: Vec<Vec2>,
    pub opaque_cells: Vec<(u16, u16)>,
    pub base_sight_terrain: SightBlock,
    pub initial_sight_block: SightBlock,
}

impl DotaMapData {
    pub(crate) fn ground_tier(&self, pos: Vec2) -> u8 {
        self.terrain.tier(pos)
    }

    pub(crate) fn in_water(&self, pos: Vec2) -> bool {
        self.terrain.water(pos)
    }
}

/// Returns the cached static Dota map geometry.
pub(crate) fn dota_map_data() -> &'static DotaMapData {
    static DATA: OnceLock<DotaMapData> = OnceLock::new();
    DATA.get_or_init(|| {
        let terrain =
            Terrain::of(dotaoss_core::DOTA_ID).expect("embedded dota terrain is registered");
        let trees = terrain.tree_positions();
        let grid = terrain.fow_walls();
        let opaque_cells = terrain.fow_wall_cells();
        let tier_at = |at: Vec2| terrain.tier(at);
        let base_sight_terrain = SightBlock::of_terrain(&tier_at, &grid);
        let initial_sight_block =
            base_sight_terrain.with_trees(&tier_at, trees.iter().copied(), []);
        DotaMapData {
            terrain,
            trees,
            opaque_cells,
            base_sight_terrain,
            initial_sight_block,
        }
    })
}

/// Maps a Dota 7.42a `m_bWorldTreeState` bit index (or `CAST_TARGET_TREE` target)
/// to its index in [`MatchInfo::trees`].
#[inline]
pub(crate) fn trm_to_dotaoss_tree(trm_id: usize) -> Option<u32> {
    TRM_TO_BMAP_TREE.get(trm_id).map(|&idx| u32::from(idx))
}

/// Returns the world position of a Dota 7.42a build 7029 tree index (`0..2405`), if in range.
#[inline]
pub(crate) fn trm_tree_pos(trm_id: usize) -> Option<Vec2> {
    let dotaoss_idx = trm_to_dotaoss_tree(trm_id)? as usize;
    dota_map_data().trees.get(dotaoss_idx).copied()
}

/// Total number of world trees tracked in `m_bWorldTreeState`.
pub(crate) const fn world_tree_count() -> usize {
    WORLD_TREE_COUNT
}

/// Constructs a valid [`MatchInfo`] for the full 5v5 Dota map (`DOTA_ID`).
pub(crate) fn build_match_info(match_id: u64, picks: Vec<Pick>) -> MatchInfo {
    let map: &MapDef = dotaoss_core::map_of(dotaoss_core::DOTA_ID);
    let data = dota_map_data();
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

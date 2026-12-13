//! Dota map static geometry (`dota_map.bin`), opaque fog-blocker cells,
//! `MatchInfo` construction, and structure spatial classification.

use std::sync::OnceLock;

use dotaoss_core::{CellGrid, MapDef, SightBlock, cell_is_water, cell_tier, rules};
use dotaoss_proto::{Fixed, MatchInfo, Pick, ShopZoneView, Team, TickMode, UnitKind, Vec2};

use crate::tree_crosswalk::{TRM_TO_BMAP_TREE, WORLD_TREE_COUNT};

const BMAP_MAGIC: &[u8; 4] = b"BMAP";
const BMAP_VERSION: u16 = 1;
const TERRAIN_CELLS: usize = rules::GRID_CELLS;
const MAX_RLE_RUNS: usize = TERRAIN_CELLS * TERRAIN_CELLS;
const MAX_TREES: usize = 8_192;
const MAX_WALLS: usize = 4_096;
const MAX_WALL_POINTS: usize = 16_384;

const DOTA_MAP_BYTES: &[u8] = include_bytes!("../../dotaoss_server/src/game/config/dota_map.bin");

/// Decoded static terrain, forest, and opaque fog-blocker cells of the Dota map.
pub(crate) struct DotaMapData {
    pub trees: Vec<Vec2>,
    pub terrain_rle: Vec<(u16, u8)>,
    pub opaque_cells: Vec<(u16, u16)>,
    terrain_cells: Vec<u8>,
    pub base_sight_terrain: SightBlock,
    pub initial_sight_block: SightBlock,
}

impl DotaMapData {
    fn cell_at(&self, pos: Vec2) -> u8 {
        CellGrid::cell_of(pos)
            .and_then(|(cx, cy)| self.terrain_cells.get(cy * TERRAIN_CELLS + cx))
            .copied()
            .unwrap_or(0)
    }

    pub(crate) fn ground_tier(&self, pos: Vec2) -> u8 {
        cell_tier(self.cell_at(pos))
    }

    pub(crate) fn in_water(&self, pos: Vec2) -> bool {
        cell_is_water(self.cell_at(pos))
    }
}

/// Returns the cached static Dota map geometry.
pub(crate) fn dota_map_data() -> &'static DotaMapData {
    static DATA: OnceLock<DotaMapData> = OnceLock::new();
    DATA.get_or_init(|| decode_dota_map(DOTA_MAP_BYTES).expect("embedded dota_map.bin is valid"))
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
    let catalogue = dotaoss_core::Catalogue::FULL.prefix();
    let shop = dotaoss_core::shop_entries(dotaoss_core::Catalogue::FULL);
    let secret_shops: Vec<ShopZoneView> = map.secret_shops.iter().map(|s| s.view()).collect();
    MatchInfo {
        match_id,
        map: dotaoss_core::DOTA_ID,
        tick_rate: rules::TICKS_PER_SECOND as u16,
        trees: data.trees.clone(),
        terrain_cells: TERRAIN_CELLS as u32,
        terrain_rle: data.terrain_rle.clone(),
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

fn decode_dota_map(bytes: &[u8]) -> Result<DotaMapData, &'static str> {
    let mut off = 0usize;
    let read_exact = |off: &mut usize, n: usize| -> Result<&[u8], &'static str> {
        let end = off.checked_add(n).ok_or("overflow")?;
        let slice = bytes.get(*off..end).ok_or("eof")?;
        *off = end;
        Ok(slice)
    };

    if read_exact(&mut off, 4)? != BMAP_MAGIC {
        return Err("bad BMAP magic");
    }
    let version = u16::from_le_bytes(read_exact(&mut off, 2)?.try_into().unwrap());
    if version != BMAP_VERSION {
        return Err("unsupported BMAP version");
    }

    let rle_len = u32::from_le_bytes(read_exact(&mut off, 4)?.try_into().unwrap()) as usize;
    if rle_len > MAX_RLE_RUNS {
        return Err("too many terrain RLE runs");
    }
    let mut terrain_rle = Vec::with_capacity(rle_len);
    let mut covered = 0usize;
    for _ in 0..rle_len {
        let b = read_exact(&mut off, 3)?;
        let run = u16::from_le_bytes([b[0], b[1]]);
        let cell = b[2];
        if run == 0 {
            return Err("zero terrain run");
        }
        covered += usize::from(run);
        terrain_rle.push((run, cell));
    }
    if covered != MAX_RLE_RUNS {
        return Err("invalid terrain coverage");
    }

    let tree_len = u32::from_le_bytes(read_exact(&mut off, 4)?.try_into().unwrap()) as usize;
    if tree_len > MAX_TREES {
        return Err("too many trees");
    }
    let mut trees = Vec::with_capacity(tree_len);
    for _ in 0..tree_len {
        let b = read_exact(&mut off, 4)?;
        let x = i16::from_le_bytes([b[0], b[1]]);
        let y = i16::from_le_bytes([b[2], b[3]]);
        trees.push(Vec2::from_ints(i32::from(x), i32::from(y)));
    }

    let walls_len = u32::from_le_bytes(read_exact(&mut off, 4)?.try_into().unwrap()) as usize;
    if walls_len > MAX_WALLS {
        return Err("too many walls");
    }
    let mut grid = CellGrid::open();
    let mut wall_points_total = 0usize;
    for _ in 0..walls_len {
        let pts_len = u32::from_le_bytes(read_exact(&mut off, 4)?.try_into().unwrap()) as usize;
        wall_points_total = wall_points_total.saturating_add(pts_len);
        if wall_points_total > MAX_WALL_POINTS {
            return Err("too many wall vertices");
        }
        let mut wall = Vec::with_capacity(pts_len);
        for _ in 0..pts_len {
            let b = read_exact(&mut off, 4)?;
            let x = i16::from_le_bytes([b[0], b[1]]);
            let y = i16::from_le_bytes([b[2], b[3]]);
            wall.push((x, y));
        }
        for seg in wall.windows(2) {
            let a = Vec2::from_ints(i32::from(seg[0].0), i32::from(seg[0].1));
            let b = Vec2::from_ints(i32::from(seg[1].0), i32::from(seg[1].1));
            if a.within(b, rules::units(rules::FOW_BLOCKER_SPAN)) {
                close_segment(&mut grid, a, b);
            }
        }
    }

    if off != bytes.len() {
        return Err("trailing BMAP bytes");
    }

    let mut opaque_cells = Vec::new();
    for cy in 0..rules::GRID_CELLS {
        for cx in 0..rules::GRID_CELLS {
            if !grid.cell_open(cx, cy) {
                opaque_cells.push((cx as u16, cy as u16));
            }
        }
    }

    let mut terrain_cells = Vec::with_capacity(MAX_RLE_RUNS);
    for &(run, cell) in &terrain_rle {
        terrain_cells.resize(terrain_cells.len() + usize::from(run), cell);
    }

    let tier_at = |at: Vec2| -> u8 {
        CellGrid::cell_of(at)
            .and_then(|(cx, cy)| terrain_cells.get(cy * TERRAIN_CELLS + cx))
            .map(|&cell| cell_tier(cell))
            .unwrap_or(0)
    };
    let base_sight_terrain = SightBlock::of_terrain(&tier_at, &grid);
    let initial_sight_block = base_sight_terrain.with_trees(&tier_at, trees.iter().copied(), []);

    Ok(DotaMapData {
        trees,
        terrain_rle,
        opaque_cells,
        terrain_cells,
        base_sight_terrain,
        initial_sight_block,
    })
}

fn close_segment(grid: &mut CellGrid, a: Vec2, b: Vec2) {
    let dx = i64::from(b.x.raw) - i64::from(a.x.raw);
    let dy = i64::from(b.y.raw) - i64::from(a.y.raw);
    let sample = i64::from(rules::GRID_CELL_SIZE) << 15;
    let len = dx.abs().max(dy.abs());
    let steps = (len / sample + 1).max(1);
    for i in 0..=steps {
        let p = Vec2 {
            x: Fixed {
                raw: (i64::from(a.x.raw) + dx * i / steps) as i32,
            },
            y: Fixed {
                raw: (i64::from(a.y.raw) + dy * i / steps) as i32,
            },
        };
        if let Some((cx, cy)) = CellGrid::cell_of(p) {
            grid.close_cell(cx, cy);
        }
    }
}

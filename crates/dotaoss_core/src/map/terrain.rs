//! What of each map is baked from its package: terrain cells, trees, and vision blocker walls.

use std::fmt;
use std::sync::OnceLock;

use dotaoss_proto::{Fixed, MapEdition, MapId, Vec2};

use crate::{
    CellGrid, DEMO_ID, DOTA_ID, MAPS, MapDef, cell_blocks_flight, cell_is_walkable, cell_is_water,
    cell_tier, rules,
};

pub use dotaoss_data::map::{DEMO_MAP_BYTES, DOTA_MAP_BYTES, TRM_TO_MAP_TREE, earlier_map};

/// Cells per terrain axis: the layout of [`crate::rules::GRID_CELLS`].
pub const TERRAIN_CELLS: usize = rules::GRID_CELLS;

const DMAP_MAGIC: &[u8; 4] = b"DMAP";
const DMAP_VERSION: u16 = 1;
const MAX_RLE_RUNS: usize = TERRAIN_CELLS * TERRAIN_CELLS;
const MAX_TREES: usize = 8_192;
const MAX_WALLS: usize = 4_096;
const MAX_WALL_POINTS: usize = 16_384;

/// One vision blocker polyline: consecutive vertices in world coordinates.
pub type FowBlockerWall = Box<[(i16, i16)]>;

/// The forest, vision blockers, and decoded ground of one map.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Terrain {
    /// The forest, tree by tree. Empty for a map with none.
    pub trees: Box<[(i16, i16)]>,
    /// Trees this close to a lane centerline are dropped, in world units.
    /// Zero keeps every tree.
    pub lane_clear: i32,
    /// The map's own vision blocker walls. Empty for a map with none.
    pub fow_blockers: Box<[FowBlockerWall]>,
    /// The baked ground, run-length encoded: walkability, elevation tiers
    /// and water, cell by cell.
    pub terrain_rle: Box<[(u16, u8)]>,
    /// Decoded terrain cells (`TERRAIN_CELLS * TERRAIN_CELLS`), row-major.
    pub cells: Box<[u8]>,
}

/// Alias for [`Terrain`].
pub type MapTerrain = Terrain;

impl Terrain {
    /// Look up the embedded static terrain for a validated [`MapId`].
    pub fn of(map: MapId) -> Option<&'static Terrain> {
        Self::of_edition(map, MapEdition::From7023)
    }

    /// Look up the embedded static terrain for a validated `(map, edition)` pair.
    ///
    /// Each [`MapEdition`] variant is permanently bound to its own terrain asset so a future map
    /// change never silently alters how older recordings decode.
    pub fn of_edition(map: MapId, edition: MapEdition) -> Option<&'static Terrain> {
        if map == DOTA_ID {
            Some(match edition {
                MapEdition::From7023 => dota_7023_terrain(),
                MapEdition::Until6999 => dota_earlier_terrain(),
            })
        } else if map == DEMO_ID {
            Some(demo_terrain())
        } else {
            None
        }
    }

    /// The raw cell byte under `at`, or zero off the map.
    #[inline]
    pub fn cell(&self, at: Vec2) -> u8 {
        CellGrid::cell_of(at)
            .and_then(|(cx, cy)| self.cells.get(cy * TERRAIN_CELLS + cx))
            .copied()
            .unwrap_or(0)
    }

    /// The elevation tier under `at`; zero off the map.
    #[inline]
    pub fn tier(&self, at: Vec2) -> u8 {
        cell_tier(self.cell(at))
    }

    /// Whether the terrain itself allows standing at `at`.
    #[inline]
    pub fn walkable(&self, at: Vec2) -> bool {
        cell_is_walkable(self.cell(at))
    }

    /// Whether `at` lies in river water.
    #[inline]
    pub fn water(&self, at: Vec2) -> bool {
        cell_is_water(self.cell(at))
    }

    /// Whether `at` is blocked to flying units (`dota.gnv` `0x04` perimeter or off-map).
    #[inline]
    pub fn blocks_flight(&self, at: Vec2) -> bool {
        CellGrid::cell_of(at)
            .and_then(|(cx, cy)| self.cells.get(cy * TERRAIN_CELLS + cx))
            .is_none_or(|&cell| cell_blocks_flight(cell))
    }

    /// Whether the terrain itself allows standing on grid cell `(cx, cy)`.
    #[inline]
    pub fn cell_walkable(&self, cx: usize, cy: usize) -> bool {
        cx < TERRAIN_CELLS
            && cy < TERRAIN_CELLS
            && cell_is_walkable(self.cells[cy * TERRAIN_CELLS + cx])
    }

    /// Every tree position in world coordinates.
    pub fn tree_positions(&self) -> Vec<Vec2> {
        self.trees
            .iter()
            .map(|&(x, y)| Vec2::from_ints(i32::from(x), i32::from(y)))
            .collect()
    }

    /// The fog blocker walls of this map alone, with no tree and no ground.
    pub fn fow_walls(&self) -> CellGrid {
        build_fow_walls(self)
    }

    /// Every cell a fog blocker wall of this map closes, for the wire.
    pub fn fow_wall_cells(&self) -> Vec<(u16, u16)> {
        fow_wall_cells(self)
    }
}

/// Failure decoding a binary `DMAP` map terrain blob.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapError {
    BadMagic,
    UnsupportedVersion(u16),
    UnexpectedEof,
    CountTooLarge,
    ZeroTerrainRun,
    InvalidTerrainCoverage,
    TrailingBytes,
}

impl fmt::Display for MapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::BadMagic => f.write_str("invalid map blob magic"),
            Self::UnsupportedVersion(v) => write!(f, "unsupported map blob version {v}"),
            Self::UnexpectedEof => f.write_str("unexpected end of map blob"),
            Self::CountTooLarge => f.write_str("map blob section count exceeds limit"),
            Self::ZeroTerrainRun => f.write_str("zero-length terrain RLE run in map blob"),
            Self::InvalidTerrainCoverage => {
                f.write_str("terrain RLE runs do not cover the map grid")
            }
            Self::TrailingBytes => f.write_str("trailing bytes in map blob"),
        }
    }
}

impl std::error::Error for MapError {}

struct Reader<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.offset)
    }

    fn read_exact<const N: usize>(&mut self) -> Result<[u8; N], MapError> {
        let end = self.offset.checked_add(N).ok_or(MapError::UnexpectedEof)?;
        let slice = self
            .bytes
            .get(self.offset..end)
            .ok_or(MapError::UnexpectedEof)?;
        let mut out = [0u8; N];
        out.copy_from_slice(slice);
        self.offset = end;
        Ok(out)
    }

    fn read_u8(&mut self) -> Result<u8, MapError> {
        Ok(self.read_exact::<1>()?[0])
    }

    fn read_u16(&mut self) -> Result<u16, MapError> {
        Ok(u16::from_le_bytes(self.read_exact::<2>()?))
    }

    fn read_i16(&mut self) -> Result<i16, MapError> {
        Ok(i16::from_le_bytes(self.read_exact::<2>()?))
    }

    fn read_u32(&mut self) -> Result<u32, MapError> {
        Ok(u32::from_le_bytes(self.read_exact::<4>()?))
    }

    fn read_count(&mut self, max: usize, entry_bytes: usize) -> Result<usize, MapError> {
        let count = usize::try_from(self.read_u32()?).map_err(|_| MapError::CountTooLarge)?;
        if count > max {
            return Err(MapError::CountTooLarge);
        }
        let needed = count
            .checked_mul(entry_bytes)
            .ok_or(MapError::CountTooLarge)?;
        if needed > self.remaining() {
            return Err(MapError::UnexpectedEof);
        }
        Ok(count)
    }

    fn read_points(&mut self, max: usize) -> Result<Box<[(i16, i16)]>, MapError> {
        let len = self.read_count(max, 4)?;
        let mut points = Vec::with_capacity(len);
        for _ in 0..len {
            let x = self.read_i16()?;
            let y = self.read_i16()?;
            points.push((x, y));
        }
        Ok(points.into_boxed_slice())
    }
}

/// Decode a little-endian `DMAP` v1 binary terrain blob with an explicit `lane_clear` radius.
pub fn decode_map_blob(bytes: &[u8], lane_clear: i32) -> Result<Terrain, MapError> {
    let mut reader = Reader::new(bytes);
    if &reader.read_exact::<4>()? != DMAP_MAGIC {
        return Err(MapError::BadMagic);
    }
    let version = reader.read_u16()?;
    if version != DMAP_VERSION {
        return Err(MapError::UnsupportedVersion(version));
    }

    let rle_len = reader.read_count(MAX_RLE_RUNS, 3)?;
    let mut terrain_rle = Vec::with_capacity(rle_len);
    let mut cells = Vec::with_capacity(MAX_RLE_RUNS);
    let mut covered: usize = 0;
    for _ in 0..rle_len {
        let run = reader.read_u16()?;
        let cell = reader.read_u8()?;
        if run == 0 {
            return Err(MapError::ZeroTerrainRun);
        }
        covered = covered
            .checked_add(usize::from(run))
            .filter(|&n| n <= MAX_RLE_RUNS)
            .ok_or(MapError::InvalidTerrainCoverage)?;
        terrain_rle.push((run, cell));
        cells.resize(covered, cell);
    }
    if covered != MAX_RLE_RUNS {
        return Err(MapError::InvalidTerrainCoverage);
    }

    let trees = reader.read_points(MAX_TREES)?;

    let walls_len = reader.read_count(MAX_WALLS, 4)?;
    let mut fow_blockers = Vec::with_capacity(walls_len);
    let mut remaining_wall_points = MAX_WALL_POINTS;
    for _ in 0..walls_len {
        let points = reader.read_points(remaining_wall_points)?;
        remaining_wall_points -= points.len();
        fow_blockers.push(points);
    }

    if reader.remaining() != 0 {
        return Err(MapError::TrailingBytes);
    }

    Ok(Terrain {
        trees,
        lane_clear,
        fow_blockers: fow_blockers.into_boxed_slice(),
        terrain_rle: terrain_rle.into_boxed_slice(),
        cells: cells.into_boxed_slice(),
    })
}

/// The Dota 7.42a map terrain for builds 7023..=7029 ([`MapEdition::From7023`]).
///
/// Bound permanently to [`MapEdition::From7023`] so recordings referencing that edition never
/// silently shift if a later patch introduces a new map layout.
pub fn dota_7023_terrain() -> &'static Terrain {
    static DOTA_7023: OnceLock<Terrain> = OnceLock::new();
    DOTA_7023.get_or_init(|| {
        decode_map_blob(DOTA_MAP_BYTES, rules::TREE_LANE_CLEAR)
            .expect("embedded dota_map.bin must be valid")
    })
}

/// The active Dota map's forest and ground, shared by every live match played on it.
pub fn dota_terrain() -> &'static Terrain {
    dota_7023_terrain()
}

/// The earlier Dota 7.42a map revision (builds up to 6999, [`MapEdition::Until6999`]), derived
/// from [`dota_7023_terrain`] plus the committed edition delta in [`earlier_map`].
pub fn dota_earlier_terrain() -> &'static Terrain {
    static EARLIER: OnceLock<Terrain> = OnceLock::new();
    EARLIER.get_or_init(|| {
        let mut terrain = dota_7023_terrain().clone();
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
        terrain.terrain_rle = terrain
            .cells
            .chunk_by(|a, b| a == b)
            .flat_map(|run| run.chunks(usize::from(u16::MAX)))
            .map(|run| (run.len() as u16, run[0]))
            .collect();
        terrain.fow_blockers[earlier_map::WALL_INDEX] = earlier_map::WALL.into();
        terrain.trees = trees.into_boxed_slice();
        terrain
    })
}

/// The hero demo map's forest and ground.
pub fn demo_terrain() -> &'static Terrain {
    static DEMO: OnceLock<Terrain> = OnceLock::new();
    DEMO.get_or_init(|| {
        decode_map_blob(DEMO_MAP_BYTES, 0).expect("embedded demo_map.bin must be valid")
    })
}

#[derive(Clone, Copy)]
enum TerrainKind {
    Dota,
    Demo,
}

/// Every map's forest and ground, indexed like [`MAPS`]: `dota` (0) and `demo` (1).
const TERRAINS: [TerrainKind; MAPS.len()] = [TerrainKind::Dota, TerrainKind::Demo];

/// The forest and ground of a map.
pub fn terrain_of(map: &MapDef) -> &'static Terrain {
    match TERRAINS[map.index()] {
        TerrainKind::Dota => dota_terrain(),
        TerrainKind::Demo => demo_terrain(),
    }
}

/// The fog blocker walls of a map alone, with no tree and no ground.
pub fn build_fow_walls(terrain: &Terrain) -> CellGrid {
    let mut grid = CellGrid::open();
    for wall in &terrain.fow_blockers {
        for seg in wall.windows(2) {
            let a = Vec2::from_ints(i32::from(seg[0].0), i32::from(seg[0].1));
            let b = Vec2::from_ints(i32::from(seg[1].0), i32::from(seg[1].1));
            // A named group holds several separate walls; only close nodes
            // span a wall between them.
            if a.within(b, rules::units(rules::FOW_BLOCKER_SPAN)) {
                close_segment(&mut grid, a, b);
            }
        }
    }
    grid
}

/// Every cell a fog blocker wall of a map closes, for the wire.
pub fn fow_wall_cells(terrain: &Terrain) -> Vec<(u16, u16)> {
    let grid = build_fow_walls(terrain);
    let mut out = Vec::new();
    for cy in 0..rules::GRID_CELLS {
        for cx in 0..rules::GRID_CELLS {
            if !grid.cell_open(cx, cy) {
                out.push((cx as u16, cy as u16));
            }
        }
    }
    out
}

/// Closes every cell a segment passes through, sampled every half-cell.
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

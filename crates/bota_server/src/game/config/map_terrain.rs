//! What of each map is published with the match rather than known before
//! it: the forest and the ground.

use std::fmt;
use std::sync::OnceLock;

use bota_core::{MAPS, MapDef, rules};

use crate::game::{DEMO_MAP_BYTES, DOTA_MAP_BYTES};

/// Cells per terrain axis: the layout of [`bota_core::rules::GRID_CELLS`].
pub const TERRAIN_CELLS: usize = bota_core::rules::GRID_CELLS;

const BMAP_MAGIC: &[u8; 4] = b"BMAP";
const BMAP_VERSION: u16 = 1;
const MAX_RLE_RUNS: usize = TERRAIN_CELLS * TERRAIN_CELLS;
const MAX_TREES: usize = 8_192;
const MAX_WALLS: usize = 4_096;
const MAX_WALL_POINTS: usize = 16_384;

/// One vision blocker polyline: consecutive vertices in world coordinates.
pub type FowBlockerWall = Box<[(i16, i16)]>;

/// The forest and the ground of one map.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapTerrain {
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
}

/// Failure decoding a binary `BMAP` map terrain blob.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MapBlobError {
    BadMagic,
    UnsupportedVersion(u16),
    UnexpectedEof,
    CountTooLarge,
    ZeroTerrainRun,
    InvalidTerrainCoverage,
    TrailingBytes,
}

impl fmt::Display for MapBlobError {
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

impl std::error::Error for MapBlobError {}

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

    fn read_exact<const N: usize>(&mut self) -> Result<[u8; N], MapBlobError> {
        let end = self
            .offset
            .checked_add(N)
            .ok_or(MapBlobError::UnexpectedEof)?;
        let slice = self
            .bytes
            .get(self.offset..end)
            .ok_or(MapBlobError::UnexpectedEof)?;
        let mut out = [0u8; N];
        out.copy_from_slice(slice);
        self.offset = end;
        Ok(out)
    }

    fn read_u8(&mut self) -> Result<u8, MapBlobError> {
        Ok(self.read_exact::<1>()?[0])
    }

    fn read_u16(&mut self) -> Result<u16, MapBlobError> {
        Ok(u16::from_le_bytes(self.read_exact::<2>()?))
    }

    fn read_i16(&mut self) -> Result<i16, MapBlobError> {
        Ok(i16::from_le_bytes(self.read_exact::<2>()?))
    }

    fn read_u32(&mut self) -> Result<u32, MapBlobError> {
        Ok(u32::from_le_bytes(self.read_exact::<4>()?))
    }

    fn read_count(&mut self, max: usize, entry_bytes: usize) -> Result<usize, MapBlobError> {
        let count = usize::try_from(self.read_u32()?).map_err(|_| MapBlobError::CountTooLarge)?;
        if count > max {
            return Err(MapBlobError::CountTooLarge);
        }
        let needed = count
            .checked_mul(entry_bytes)
            .ok_or(MapBlobError::CountTooLarge)?;
        if needed > self.remaining() {
            return Err(MapBlobError::UnexpectedEof);
        }
        Ok(count)
    }

    fn read_points(&mut self, max: usize) -> Result<Box<[(i16, i16)]>, MapBlobError> {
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

/// Decode a little-endian `BMAP` v1 binary terrain blob.
pub(crate) fn decode_map_blob(bytes: &[u8], lane_clear: i32) -> Result<MapTerrain, MapBlobError> {
    let mut reader = Reader::new(bytes);
    if &reader.read_exact::<4>()? != BMAP_MAGIC {
        return Err(MapBlobError::BadMagic);
    }
    let version = reader.read_u16()?;
    if version != BMAP_VERSION {
        return Err(MapBlobError::UnsupportedVersion(version));
    }

    let rle_len = reader.read_count(MAX_RLE_RUNS, 3)?;
    let mut terrain_rle = Vec::with_capacity(rle_len);
    let mut covered: usize = 0;
    for _ in 0..rle_len {
        let run = reader.read_u16()?;
        let cell = reader.read_u8()?;
        if run == 0 {
            return Err(MapBlobError::ZeroTerrainRun);
        }
        covered = covered
            .checked_add(usize::from(run))
            .filter(|&n| n <= MAX_RLE_RUNS)
            .ok_or(MapBlobError::InvalidTerrainCoverage)?;
        terrain_rle.push((run, cell));
    }
    if covered != MAX_RLE_RUNS {
        return Err(MapBlobError::InvalidTerrainCoverage);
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
        return Err(MapBlobError::TrailingBytes);
    }

    Ok(MapTerrain {
        trees,
        lane_clear,
        fow_blockers: fow_blockers.into_boxed_slice(),
        terrain_rle: terrain_rle.into_boxed_slice(),
    })
}

/// The Dota map's forest and ground, shared by every map played on it.
pub fn dota_terrain() -> &'static MapTerrain {
    static DOTA: OnceLock<MapTerrain> = OnceLock::new();
    DOTA.get_or_init(|| {
        decode_map_blob(DOTA_MAP_BYTES, rules::TREE_LANE_CLEAR)
            .expect("embedded dota_map.bin must be valid")
    })
}

/// The hero demo map's forest and ground.
pub fn demo_terrain() -> &'static MapTerrain {
    static DEMO: OnceLock<MapTerrain> = OnceLock::new();
    DEMO.get_or_init(|| {
        decode_map_blob(DEMO_MAP_BYTES, 0).expect("embedded demo_map.bin must be valid")
    })
}

#[derive(Clone, Copy)]
enum TerrainKind {
    Dota,
    Demo,
}

/// Every map's forest and ground, indexed like [`MAPS`].
const TERRAINS: [TerrainKind; MAPS.len()] = [
    TerrainKind::Dota,
    TerrainKind::Demo,
    TerrainKind::Dota,
    TerrainKind::Demo,
];

/// The forest and ground of a map.
pub fn terrain_of(map: &MapDef) -> &'static MapTerrain {
    match TERRAINS[map.index()] {
        TerrainKind::Dota => dota_terrain(),
        TerrainKind::Demo => demo_terrain(),
    }
}

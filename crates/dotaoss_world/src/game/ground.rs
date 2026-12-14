//! The ground: elevation tiers, water and terrain walkability.

use dotaoss_core::{CellGrid, cell_blocks_flight, cell_is_walkable, cell_is_water, cell_tier};
use dotaoss_proto::Vec2;

use crate::game::{GroundZone, TERRAIN_CELLS, World};

impl World {
    pub fn in_water(&self, pos: Vec2) -> bool {
        self.ground.in_water(
            pos,
            self.tick,
            self.owned_effects.records.ground_zones.iter(),
        )
    }

    /// The way the river's Wandering Waters flow under a position, if they do: the one stream
    /// predicate the speed fold and the dirty-stats gate share.
    pub(super) fn stream_flow(&self, pos: Vec2) -> Option<Vec2> {
        self.ground.stream_flow(self.map.water_streams, pos)
    }
}

/// The decoded terrain, one byte per passability cell.
///
/// Bit 7 is ground the map's own gridnav calls walkable, bit 6 is river
/// water, the low bits are the elevation tier in 128-unit steps.
#[derive(Clone, Debug)]
pub struct Ground {
    cells: Vec<u8>,
}

impl Ground {
    /// The ground a map stands on, decoded from its baked table.
    pub fn of(terrain: &crate::game::MapTerrain) -> Ground {
        let expected = TERRAIN_CELLS * TERRAIN_CELLS;
        let mut cells = Vec::with_capacity(expected);
        for &(run, value) in &terrain.terrain_rle {
            let count = usize::from(run);
            assert!(
                count <= expected - cells.len(),
                "terrain RLE overflows {expected} cells"
            );
            cells.extend(std::iter::repeat_n(value, count));
        }
        assert_eq!(cells.len(), expected);
        Ground { cells }
    }

    /// The cell under a position as [`CellGrid::cell_of`] places it: the
    /// map's outer edge in the last cell, anything off the map nowhere.
    fn cell(&self, pos: Vec2) -> u8 {
        CellGrid::cell_of(pos).map_or(0, |(cx, cy)| self.cells[cy * TERRAIN_CELLS + cx])
    }

    /// The elevation tier under a position; zero off the map.
    pub fn tier(&self, pos: Vec2) -> u8 {
        cell_tier(self.cell(pos))
    }

    /// Whether a position lies in river water.
    pub fn water(&self, pos: Vec2) -> bool {
        cell_is_water(self.cell(pos))
    }

    /// The way a Wandering Waters stream flows under a position: only in the map's river water
    /// and inside a stream's tube. A puddle a spell leaves is water but no stream.
    pub(super) fn stream_flow(
        &self,
        streams: &[&[dotaoss_core::StreamNode]],
        pos: Vec2,
    ) -> Option<Vec2> {
        dotaoss_core::stream_dir(streams, pos, self.water(pos))
    }

    /// Whether a position lies in water: the river's, or a puddle a spell leaves while it lasts.
    pub(super) fn in_water<'a>(
        &self,
        pos: Vec2,
        tick: u32,
        mut zones: impl Iterator<Item = &'a GroundZone>,
    ) -> bool {
        self.water(pos)
            || zones.any(|zone| {
                zone.water.is_some_and(|water| {
                    tick < water.expires_at && pos.within(zone.center, water.radius)
                })
            })
    }

    /// Whether a position is blocked to flying units (`dota.gnv` `0x04` perimeter or off-map).
    pub fn blocks_flight(&self, pos: Vec2) -> bool {
        CellGrid::cell_of(pos)
            .is_none_or(|(cx, cy)| cell_blocks_flight(self.cells[cy * TERRAIN_CELLS + cx]))
    }

    /// Whether the terrain itself allows standing on a cell.
    pub fn cell_walkable(&self, cx: usize, cy: usize) -> bool {
        cx < TERRAIN_CELLS
            && cy < TERRAIN_CELLS
            && cell_is_walkable(self.cells[cy * TERRAIN_CELLS + cx])
    }

    /// The wire form of a map's terrain: run-length pairs.
    pub fn wire_rle(terrain: &crate::game::MapTerrain) -> Vec<(u16, u8)> {
        terrain.terrain_rle.to_vec()
    }
}

#[cfg(test)]
mod tests {
    use dotaoss_core::rules;
    use dotaoss_proto::{Fixed, Vec2};

    use super::*;

    const LAST: usize = TERRAIN_CELLS - 1;

    /// Walkable ground of tier 1, with the first cell on tier 3 and the
    /// last row and column on tier 2, so each edge reads apart.
    fn ground() -> Ground {
        let mut cells = vec![0x81; TERRAIN_CELLS * TERRAIN_CELLS];
        for i in 0..TERRAIN_CELLS {
            cells[i * TERRAIN_CELLS + LAST] = 0x82;
            cells[LAST * TERRAIN_CELLS + i] = 0x82;
        }
        cells[0] = 0x83;
        Ground { cells }
    }

    fn at(x: i32, y: i32) -> Vec2 {
        Vec2 {
            x: Fixed { raw: x },
            y: Fixed { raw: y },
        }
    }

    #[test]
    fn the_outer_map_edge_reads_the_last_cell() {
        let ground = ground();
        let edge = Fixed::from_int(rules::MAP_SIZE).raw;
        assert_eq!(ground.tier(at(edge, 0)), 2);
        assert_eq!(ground.tier(at(0, edge)), 2);
        assert_eq!(ground.tier(at(edge, edge)), 2);
    }

    #[test]
    fn a_position_just_below_zero_is_off_the_map() {
        let ground = ground();
        assert_eq!(ground.tier(at(0, 0)), 3);
        for below in [-1, Fixed::from_int(-(rules::GRID_CELL_SIZE - 1)).raw] {
            assert_eq!(ground.tier(at(below, 0)), 0, "x {below}");
            assert_eq!(ground.tier(at(0, below)), 0, "y {below}");
        }
    }

    #[test]
    fn a_position_past_the_edge_is_off_the_map() {
        let ground = ground();
        let past = Fixed::from_int(rules::MAP_SIZE).raw + 1;
        assert_eq!(ground.tier(at(past, 0)), 0);
        assert_eq!(ground.tier(at(0, past)), 0);
    }
}

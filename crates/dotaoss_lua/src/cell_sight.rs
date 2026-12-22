//! Which cells of the map a team sees, worked out one at a time.

use dotaoss_core::{CellGrid, rules::GRID_CELLS};
use dotaoss_proto::Vec2;

const WORDS: usize = (GRID_CELLS * GRID_CELLS).div_ceil(64);

/// The cells asked about on one tick. Each is worked out at the first question about it: a few questions
/// then cost a few rays, not a ray to every cell in reach of the team's eyes.
#[derive(Debug)]
pub(crate) struct CellSight {
    /// One bit per cell, row-major from the south-west: worked out already, and seen.
    asked: Box<[u64; WORDS]>,
    seen: Box<[u64; WORDS]>,
}

impl Default for CellSight {
    fn default() -> Self {
        Self {
            asked: Box::new([0; WORDS]),
            seen: Box::new([0; WORDS]),
        }
    }
}

impl CellSight {
    /// Forgets the answers, which hold for one tick.
    pub fn forget(&mut self) {
        self.asked.fill(0);
        self.seen.fill(0);
    }

    /// Whether the team sees the middle of the cell that holds `at`, by `sees` when nobody asked before.
    /// Nothing off the map is seen.
    pub fn answer(&mut self, at: Vec2, sees: impl FnOnce(Vec2) -> bool) -> bool {
        let Some((x, y)) = CellGrid::cell_of(at) else {
            return false;
        };
        let cell = y * GRID_CELLS + x;
        let (word, bit) = (cell / 64, 1u64 << (cell % 64));
        if self.asked[word] & bit == 0 {
            self.asked[word] |= bit;
            if sees(CellGrid::cell_center((x, y))) {
                self.seen[word] |= bit;
            }
        }
        self.seen[word] & bit != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cell_is_worked_out_once_a_tick_and_only_when_asked_about() {
        let mut cells = CellSight::default();
        let mut worked_out = 0;
        let mut ask = |cells: &mut CellSight, at: Vec2, seen: bool| {
            cells.answer(at, |_| {
                worked_out += 1;
                seen
            })
        };
        let middle = CellGrid::cell_center((40, 200));
        let same_cell = middle + Vec2::from_ints(20, -20);
        let neighbour = CellGrid::cell_center((41, 200));
        assert!(ask(&mut cells, middle, true));
        assert!(ask(&mut cells, same_cell, false));
        assert!(!ask(&mut cells, neighbour, false));
        assert!(!ask(&mut cells, Vec2::from_ints(30_000, 0), true));
        cells.forget();
        assert!(!ask(&mut cells, middle, false));
        assert_eq!(worked_out, 3);
    }
}

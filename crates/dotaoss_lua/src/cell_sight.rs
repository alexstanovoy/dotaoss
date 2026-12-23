//! Which cells of the map a team sees, worked out one at a time.

use dotaoss_core::{CellGrid, rules::GRID_CELLS};
use dotaoss_proto::Vec2;

const WORDS: usize = (GRID_CELLS * GRID_CELLS).div_ceil(64);

/// The most cells worked out one at a time on a tick. A script that asks about more is sweeping the map: the
/// next question lights all of it at once, so that no number of questions costs more than that.
pub(crate) const SINGLE_CELLS: u16 = 1_024;

/// The cells asked about on one tick. Each is worked out at the first question about it: a few questions
/// then cost a few rays, not a ray to every cell in reach of the team's eyes.
#[derive(Debug)]
pub(crate) struct CellSight {
    /// One bit per cell, row-major from the south-west: worked out already, and seen.
    asked: Box<[u64; WORDS]>,
    seen: Box<[u64; WORDS]>,
    /// The bits set in `asked`.
    asked_count: u16,
    /// Whether `seen` holds the answer for every cell.
    all_lit: bool,
}

impl Default for CellSight {
    fn default() -> Self {
        Self {
            asked: Box::new([0; WORDS]),
            seen: Box::new([0; WORDS]),
            asked_count: 0,
            all_lit: false,
        }
    }
}

impl CellSight {
    /// Forgets the answers, which hold for one tick. After a tick without questions there is nothing to do.
    pub fn forget(&mut self) {
        if self.asked_count > 0 {
            self.asked.fill(0);
            self.seen.fill(0);
            self.asked_count = 0;
            self.all_lit = false;
        }
    }

    /// Whether the team sees the middle of the cell that holds `at`. When nobody asked before, `sees` answers
    /// for this cell, or `light` for the whole map after [`SINGLE_CELLS`] such questions. Nothing off the map
    /// is seen.
    pub fn answer(
        &mut self,
        at: Vec2,
        sees: impl FnOnce(Vec2) -> bool,
        light: impl FnOnce(&mut [u64]),
    ) -> bool {
        let Some((x, y)) = CellGrid::cell_of(at) else {
            return false;
        };
        let cell = y * GRID_CELLS + x;
        let (word, bit) = (cell / 64, 1u64 << (cell % 64));
        if !self.all_lit && self.asked[word] & bit == 0 {
            if self.asked_count == SINGLE_CELLS {
                light(&mut self.seen[..]);
                self.all_lit = true;
            } else {
                self.asked_count += 1;
                self.asked[word] |= bit;
                if sees(CellGrid::cell_center((x, y))) {
                    self.seen[word] |= bit;
                }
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
            let sees = |_| {
                worked_out += 1;
                seen
            };
            cells.answer(at, sees, |_| panic!("a few questions light no map"))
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

    #[test]
    fn a_sweep_of_the_map_lights_it_once_and_works_out_no_more_cells() {
        let is_seen = |cell: usize| cell.is_multiple_of(3);
        let mut cells = CellSight::default();
        for _tick in 0..2 {
            let (mut worked_out, mut lit) = (0, 0);
            // Twice over: what was answered one at a time and what was lit are both remembered.
            for cell in (0..GRID_CELLS * GRID_CELLS).chain(0..GRID_CELLS * GRID_CELLS) {
                let middle = CellGrid::cell_center((cell % GRID_CELLS, cell / GRID_CELLS));
                let sees = |_| {
                    worked_out += 1;
                    is_seen(cell)
                };
                let light = |seen: &mut [u64]| {
                    lit += 1;
                    for cell in 0..GRID_CELLS * GRID_CELLS {
                        seen[cell / 64] |= u64::from(is_seen(cell)) << (cell % 64);
                    }
                };
                assert_eq!(cells.answer(middle, sees, light), is_seen(cell), "{cell}");
                let expected = if cell < SINGLE_CELLS.into() { lit } else { 1 };
                assert_eq!(lit, expected, "the map is lit by question {cell}");
            }
            assert_eq!((worked_out, lit), (SINGLE_CELLS, 1));
            cells.forget();
        }
    }
}

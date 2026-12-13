//! One bit per terrain cell.

use dotaoss_proto::{Fixed, Vec2};

use crate::rules;

/// One bit per cell of the map's terrain layout, row-major: `true` is open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellGrid {
    /// The bits, 64 cells to a word.
    bits: Vec<u64>,
}

impl CellGrid {
    pub fn open() -> CellGrid {
        CellGrid {
            bits: vec![u64::MAX; rules::GRID_CELLS * rules::GRID_CELLS / 64],
        }
    }

    /// The cell a position falls into. The outer map edge belongs to the last cell.
    #[inline]
    pub fn cell_of(pos: Vec2) -> Option<(usize, usize)> {
        let bounds = 0..=Fixed::from_int(rules::MAP_SIZE).raw;
        if !bounds.contains(&pos.x.raw) || !bounds.contains(&pos.y.raw) {
            return None;
        }
        let axis = |coordinate: Fixed| {
            (coordinate.to_int() as usize / rules::GRID_CELL_SIZE as usize)
                .min(rules::GRID_CELLS - 1)
        };
        Some((axis(pos.x), axis(pos.y)))
    }

    #[inline]
    pub(crate) fn index(cx: usize, cy: usize) -> Option<usize> {
        (cx < rules::GRID_CELLS && cy < rules::GRID_CELLS).then(|| cy * rules::GRID_CELLS + cx)
    }

    /// The centre of a cell.
    #[inline]
    pub fn cell_center(cell: (usize, usize)) -> Vec2 {
        Vec2::from_ints(
            cell.0 as i32 * rules::GRID_CELL_SIZE + rules::GRID_CELL_SIZE / 2,
            cell.1 as i32 * rules::GRID_CELL_SIZE + rules::GRID_CELL_SIZE / 2,
        )
    }

    /// Whether a cell is on the map and open.
    #[inline]
    pub fn cell_open(&self, cx: usize, cy: usize) -> bool {
        Self::index(cx, cy).is_some_and(|idx| self.bits[idx / 64] & (1 << (idx % 64)) != 0)
    }

    /// Whether a position is on the map and in an open cell.
    #[inline]
    pub fn open_at(&self, pos: Vec2) -> bool {
        CellGrid::cell_of(pos).is_some_and(|(cx, cy)| self.cell_open(cx, cy))
    }

    /// Closes one cell on the map.
    #[inline]
    pub fn close_cell(&mut self, cx: usize, cy: usize) {
        if let Some(idx) = Self::index(cx, cy) {
            self.bits[idx / 64] &= !(1 << (idx % 64));
        }
    }

    /// Returns `(opened, closed)` cell coordinates where `other` differs from `self`.
    pub fn diff_cells(&self, other: &CellGrid) -> CellDiff {
        let mut opened = Vec::new();
        let mut closed = Vec::new();
        for (word_idx, (&old, &new)) in self.bits.iter().zip(&other.bits).enumerate() {
            let diff = old ^ new;
            if diff == 0 {
                continue;
            }
            let base = word_idx * 64;
            let mut open_bits = diff & new;
            while open_bits != 0 {
                let bit = open_bits.trailing_zeros() as usize;
                let idx = base + bit;
                opened.push((idx % rules::GRID_CELLS, idx / rules::GRID_CELLS));
                open_bits &= open_bits - 1;
            }
            let mut close_bits = diff & old;
            while close_bits != 0 {
                let bit = close_bits.trailing_zeros() as usize;
                let idx = base + bit;
                closed.push((idx % rules::GRID_CELLS, idx / rules::GRID_CELLS));
                close_bits &= close_bits - 1;
            }
        }
        CellDiff { opened, closed }
    }
}

/// Cells that opened or closed between two [`CellGrid`] states.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CellDiff {
    pub opened: Vec<(usize, usize)>,
    pub closed: Vec<(usize, usize)>,
}

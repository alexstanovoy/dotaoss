//! Every number of the generated map that is not the install's: the one place a hand correction
//! lives, each with why.

/// A correction of bits of one cell of a map's ground: the `bits` of the cell's byte take those of
/// `value`. The tool refuses one that changes nothing, so a correction the map has caught up with
/// is noticed and removed.
pub struct CellOverride {
    /// `(column, row)` from the map's south-west corner.
    pub cell: (u16, u16),
    pub bits: u8,
    pub value: u8,
}

const fn tier(column: u16, row: u16, step: u8) -> CellOverride {
    CellOverride {
        cell: (column, row),
        bits: crate::ground::TIER,
        value: step,
    }
}

/// Terrain cells that need correction after collision sampling.
pub const DOTA_CELLS: &[CellOverride] = &[];

/// The corner each side lane bends through between its two tier-one towers, in bota's frame. bota's
/// lanes are straight chords between landmarks, not Dota's own road (`path_corner` chains): one
/// bend a side lane at the midpoint between the Radiant and Dire corner apexes measured in 7.42.
/// Top: the apexes are (3171, 14437) and (3348, 14717).
/// Bottom: the apexes are (14963, 3553) and (14822, 3406).
pub const LANE_BENDS: [(&str, (i32, i32)); 2] =
    [("TOP_CORNER", (3260, 14580)), ("BOT_CORNER", (14890, 3480))];

/// Positions, in bota's frame, that the committed map has and the rule (Dota's position shifted by
/// half the map, rounded to the nearest unit, a half to the even one) does not give, by the map
/// editor id of the entity.
pub const POSITION_OVERRIDES: &[(&str, (i64, i64))] = &[];

/// Cells of the hero demo map's ground that the table made in August 2026 holds and the map's
/// collision does not give: 12 whose centre lies exactly half a step (64 units) up, which that
/// table's tool rounded down (to the even step), and one at the river's edge it left dry and on the
/// ground below. Kept so that generating the old map changes nothing.
pub const DEMO_CELLS: &[CellOverride] = &[
    tier(134, 131, 0),
    tier(133, 132, 0),
    tier(132, 133, 0),
    tier(131, 134, 0),
    tier(130, 135, 0),
    tier(129, 136, 0),
    CellOverride {
        cell: (128, 137),
        bits: crate::ground::WATER | crate::ground::TIER,
        value: 0x00,
    },
    tier(127, 138, 0),
    tier(142, 143, 0),
    tier(141, 144, 0),
    tier(138, 147, 0),
    tier(137, 148, 0),
    tier(136, 149, 0),
];

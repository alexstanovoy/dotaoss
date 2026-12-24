//! The map of Dota 7.42a as the builds up to 6999 had it, told by what differs from the one the game has now.
//!
//! Between builds 6999 and 7023 some trees beside the Dire base moved, and the ground they stood on changed. Dota
//! numbers its trees by where they stand, so a few trees that come and go shift the numbers of nearly all the others.

/// The numbers, on the map of now, of the trees the earlier one does not have.
#[rustfmt::skip]
pub(super) const TREES_OF_NOW: &[u16] = &[
    132, 134, 136, 137, 142, 143, 144, 147, 151, 157, 158, 163, 170, 171, 183, 352, 355, 1978,
    2002, 2026, 2052, 2053, 2054, 2057, 2058, 2072, 2118, 2198,
];

/// The trees only the earlier map has: their numbers there, ascending, and where they stand.
#[rustfmt::skip]
pub(super) const TREES_OF_THEN: &[(u16, (i16, i16))] = &[
    (132, (16448, 13952)), (134, (16448, 14144)), (136, (16576, 14272)), (137, (16128, 14336)),
    (142, (16192, 14528)), (143, (16320, 14528)), (149, (15040, 15616)), (152, (14976, 15744)),
    (156, (14848, 15808)), (166, (14592, 15936)), (168, (14976, 15936)), (1977, (16704, 14272)),
    (2007, (16640, 14400)), (2026, (16640, 14528)), (2046, (15936, 14592)), (2047, (16064, 14592)),
    (2055, (16512, 14656)),
];

/// Runs of ground cells that differ: the first cell's row-major index, how many there are, and what they were.
#[rustfmt::skip]
pub(super) const GROUND: &[(u32, u8, u8)] = &[
    (65060, 1, 0x82), (65348, 1, 0x82), (65636, 1, 0x82), (65924, 1, 0x82), (71947, 2, 0x02),
    (71949, 1, 0x03), (72234, 1, 0x02), (72235, 3, 0x03), (72521, 1, 0x02), (72522, 1, 0x03),
    (72523, 1, 0x83), (72524, 2, 0x03), (72809, 1, 0x02), (72810, 4, 0x03), (73097, 4, 0x23),
    (73101, 2, 0x03), (73385, 2, 0x23), (73994, 1, 0x24), (74283, 1, 0x24), (76228, 10, 0x23),
    (76238, 2, 0x21), (76240, 4, 0x22), (76516, 10, 0x23), (76526, 1, 0x22), (76527, 7, 0x21),
    (76804, 1, 0x25), (76805, 2, 0x24), (76807, 2, 0x25), (76809, 4, 0x24), (76813, 1, 0x23),
    (76814, 8, 0x22), (76824, 1, 0x22), (76861, 1, 0x22), (76862, 6, 0x82), (77092, 6, 0x25),
    (77098, 4, 0x24), (77102, 8, 0x22), (77112, 1, 0x22), (77149, 1, 0x22), (77150, 6, 0x82),
];

/// The only fog blocker wall that differs: its place among the walls, and the points it had.
pub(super) const WALL_INDEX: usize = 9;
#[rustfmt::skip]
pub(super) const WALL: &[(i16, i16)] = &[
    (6560, -704), (6624, -640), (6688, -640), (6752, -640), (6816, -576), (6880, -576),
    (6944, 2336), (7008, 2336), (7072, 2336), (7136, 2336), (7200, 2336), (7264, 2336),
    (7328, 2272), (7392, 2272), (7456, 2272), (7520, 2208), (7520, 2144), (7520, 2080),
];

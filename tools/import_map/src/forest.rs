//! The forest and the vision blocker walls: `crates/dotaoss_server/src/game/config/dota_map.rs` and
//! `dota_map.bin`, with the ground's cells.

use crate::entity::{Entity, of_class};
use crate::frame::{on_map, whole};
use crate::install::Map;

const BMAP_MAGIC: &[u8; 4] = b"BMAP";
const BMAP_VERSION: u16 = 1;

/// What a map's generated files are called.
pub struct Names {
    /// The map, as the tables' docs name it.
    pub map: &'static str,
    /// Whether its trees are ordered by their text rather than by their coordinates.
    pub trees_by_text: bool,
    /// Whether its terrain's runs stop at each row's end.
    pub runs_by_row: bool,
    /// The `pub const` name holding the `include_bytes!` slice.
    pub bytes_const: &'static str,
    /// The sibling `.bin` file name passed to `include_bytes!`.
    pub bin_file: &'static str,
}

/// The Dota map's tables.
pub const DOTA_NAMES: Names = Names {
    map: "Dota map",
    trees_by_text: true,
    runs_by_row: false,
    bytes_const: "DOTA_MAP_BYTES",
    bin_file: "dota_map.bin",
};

/// The hero demo map's tables.
pub const DEMO_NAMES: Names = Names {
    map: "hero demo map",
    trees_by_text: false,
    runs_by_row: true,
    bytes_const: "DEMO_MAP_BYTES",
    bin_file: "demo_map.bin",
};

/// A vision blocker wall: its name and its nodes.
pub type Wall = (String, Vec<(i16, i16)>);

/// Most trees a map may have.
const MAX_TREES: usize = 8_192;
/// Total terrain cells on a map grid (`CELLS * CELLS`).
const TOTAL_CELLS: usize = crate::frame::CELLS * crate::frame::CELLS;
/// Most vision blocker polylines a map may have.
const MAX_WALLS: usize = 4_096;
/// Most cumulative vision blocker vertices across all polylines on a map.
const MAX_WALL_POINTS: usize = 16_384;

/// Every tree the map spawns with, in DotaOSS's frame, in the order tree identities have had since
/// the map's table was first made: by their coordinates, or (the Dota map) by their text.
pub fn trees(map: &Map, by_text: bool) -> Result<Vec<(i16, i16)>, String> {
    let mut trees: Vec<(i16, i16)> = Vec::new();
    for tree in of_class(&map.entities, "ent_dota_tree") {
        let [x, y, _] = tree.at()?;
        let (x, y) = (whole(x), whole(y));
        if !on_map(x, y) {
            return Err(format!("tree {} at ({x}, {y}) is off the map", tree.id()));
        }
        trees.push((x as i16, y as i16));
        if trees.len() > MAX_TREES {
            return Err("more trees than any map has".into());
        }
    }
    match by_text {
        true => trees.sort_by_key(|tree| format!("{tree:?}")),
        false => trees.sort_unstable(),
    }
    Ok(trees)
}

/// The map's vision blocker walls: the nodes of each named group of `ent_fow_blocker_node`, in
/// the map's order, the groups in the order their first nodes come. Every node is kept, those
/// beyond the map's edge too: a wall from one of them into the map closes the cells it crosses.
pub fn blockers(map: &Map) -> Result<Vec<Wall>, String> {
    let mut groups: Vec<Wall> = Vec::new();
    for node in of_class(&map.entities, "ent_fow_blocker_node") {
        let name = Entity::name(&node);
        if name.is_empty() || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') {
            return Err(format!("blocker node {} has the name {name:?}", node.id()));
        }
        let [x, y, _] = node.at()?;
        let (x, y) = (whole(x), whole(y));
        let at = match groups.iter().position(|(group, _)| group == name) {
            Some(at) => at,
            None => {
                groups.push((name.to_owned(), Vec::new()));
                groups.len() - 1
            }
        };
        let fits =
            |v: i64| i16::try_from(v).map_err(|_| format!("blocker node {} at {v}", node.id()));
        groups[at].1.push((fits(x)?, fits(y)?));
    }
    Ok(groups)
}

/// The Rust wrapper file carrying the provenance header and `include_bytes!` for the binary blob.
pub fn wrapper(names: &Names, source: &str, build: &str) -> String {
    let Names {
        map,
        bytes_const,
        bin_file,
        ..
    } = *names;
    let mut out = crate::emit::header(
        &format!("The {map}'s ground, forest and vision blockers, as the map package has them."),
        source,
        build,
    );
    out.push_str(&format!(
        "\n/// Binary ground, forest and vision blocker data of the {map} (BMAP v1).\n\
         pub(crate) const {bytes_const}: &[u8] = include_bytes!({bin_file:?});\n"
    ));
    out
}

/// Encode ground RLE runs, trees and vision blocker polylines into the little-endian `BMAP` v1
/// binary format read by `dotaoss_server`.
pub fn encode_binary(
    runs: &[(u16, u8)],
    trees: &[(i16, i16)],
    blockers: &[Wall],
) -> Result<Vec<u8>, String> {
    if runs.len() > TOTAL_CELLS {
        return Err(format!(
            "terrain RLE run count {} exceeds {TOTAL_CELLS}",
            runs.len()
        ));
    }
    let mut covered: usize = 0;
    for &(length, _) in runs {
        if length == 0 {
            return Err("zero-length terrain RLE run".into());
        }
        covered = covered
            .checked_add(usize::from(length))
            .filter(|&n| n <= TOTAL_CELLS)
            .ok_or_else(|| format!("terrain RLE exceeds {TOTAL_CELLS} cells"))?;
    }
    if covered != TOTAL_CELLS {
        return Err(format!(
            "terrain RLE covers {covered} cells, expected {TOTAL_CELLS}"
        ));
    }
    if trees.len() > MAX_TREES {
        return Err(format!("tree count {} exceeds {MAX_TREES}", trees.len()));
    }
    if blockers.len() > MAX_WALLS {
        return Err(format!(
            "vision blocker count {} exceeds {MAX_WALLS}",
            blockers.len()
        ));
    }
    let mut total_wall_points: usize = 0;
    for (_, nodes) in blockers {
        total_wall_points = total_wall_points
            .checked_add(nodes.len())
            .filter(|&n| n <= MAX_WALL_POINTS)
            .ok_or_else(|| format!("vision blocker vertices exceed {MAX_WALL_POINTS}"))?;
    }

    let capacity =
        18 + runs.len() * 3 + trees.len() * 4 + blockers.len() * 4 + total_wall_points * 4;
    let mut out = Vec::with_capacity(capacity);
    out.extend_from_slice(BMAP_MAGIC);
    out.extend_from_slice(&BMAP_VERSION.to_le_bytes());

    let push_len = |out: &mut Vec<u8>, len: usize| {
        out.extend_from_slice(&(len as u32).to_le_bytes());
    };

    push_len(&mut out, runs.len());
    for &(length, cell) in runs {
        out.extend_from_slice(&length.to_le_bytes());
        out.push(cell);
    }

    push_len(&mut out, trees.len());
    for &(x, y) in trees {
        out.extend_from_slice(&x.to_le_bytes());
        out.extend_from_slice(&y.to_le_bytes());
    }

    push_len(&mut out, blockers.len());
    for (_, nodes) in blockers {
        push_len(&mut out, nodes.len());
        for &(x, y) in nodes {
            out.extend_from_slice(&x.to_le_bytes());
            out.extend_from_slice(&y.to_le_bytes());
        }
    }

    Ok(out)
}

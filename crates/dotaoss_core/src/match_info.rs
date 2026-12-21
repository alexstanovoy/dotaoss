//! Match setup shared by replay projection, vision, and live sessions.

use std::fmt;
use std::sync::Arc;

use dotaoss_proto::limits::{
    MAX_OPAQUE_CELLS, MAX_SEATS, MAX_SHOP_COMPONENTS, MAX_SHOP_RECIPES, MAX_STATIC_TREES,
    MAX_TERRAIN_RUNS,
};
use dotaoss_proto::{Fixed, ItemId, MapId, MatchInfo, MatchRules, Pick, ShopEntry, TickRate, Vec2};

use crate::{Catalogue, CellGrid, cell_tier, rules};

/// Maximum number of shop entries, one for each item there is.
pub const MAX_SHOP_ITEMS: usize = crate::ITEMS.len();
/// Most items in the first recipe tree, including the item itself.
pub const MAX_RECIPE_TREE: usize = 64;
/// Maximum terrain axis accepted from match metadata.
pub const MAX_TERRAIN_AXIS: u32 = 512;

/// The validated map and roster that a projector or session reads from the match opener.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchGeometry {
    map: MapId,
    rules: MatchRules,
    schedule: rules::MatchSchedule,
    roster: Vec<Pick>,
    trees: Vec<Vec2>,
    terrain_cells: u32,
    terrain_rle: Vec<(u16, u8)>,
    opaque_cells: Vec<(u16, u16)>,
    terrain: Vec<u8>,
    catalogue: Catalogue,
    cheats: bool,
    neutral_items: bool,
}

impl MatchGeometry {
    /// Validates the match opener before decoding its terrain or using its rules.
    pub fn new(info: &MatchInfo) -> Result<Arc<Self>, MatchInfoError> {
        let rate = info.tick_rate().map_err(|_| {
            if info.tick_rate == 0 {
                return MatchInfoError::ZeroTickRate;
            }
            MatchInfoError::RuleOutOfRange(crate::RuleBoundError {
                field: "tick_rate",
                value: i64::from(info.tick_rate),
                min: i64::from(TickRate::MIN),
                max: i64::from(TickRate::MAX),
            })
        })?;
        crate::validate_map_id(info.map).map_err(|_| MatchInfoError::UnsupportedMap(info.map))?;
        if info.picks.is_empty() || info.picks.len() > MAX_SEATS {
            return Err(MatchInfoError::SeatCount(info.picks.len()));
        }
        validate_picks(&info.picks)?;
        let (catalogue, schedule) = validate_static_inputs(info, rate)?;
        let mut roster = info.picks.clone();
        roster.sort_by_key(|pick| pick.slot);
        Ok(Arc::new(Self {
            map: info.map,
            rules: info.rules,
            schedule,
            roster,
            trees: info.trees.clone(),
            terrain_cells: info.terrain_cells,
            terrain_rle: info.terrain_rle.clone(),
            opaque_cells: info.opaque_cells.clone(),
            terrain: decode_terrain(info),
            catalogue,
            cheats: info.cheats,
            neutral_items: info.neutral_items,
        }))
    }

    /// Validated game timing shared by live sessions and replay projection.
    pub const fn schedule(&self) -> rules::MatchSchedule {
        self.schedule
    }

    pub const fn map(&self) -> MapId {
        self.map
    }

    pub const fn rules(&self) -> &MatchRules {
        &self.rules
    }

    /// Every seat and its hero, sorted by slot.
    pub fn roster(&self) -> &[Pick] {
        &self.roster
    }

    /// Every tree on the starting map.
    pub fn trees(&self) -> &[Vec2] {
        &self.trees
    }

    pub const fn terrain_cells(&self) -> u32 {
        self.terrain_cells
    }

    pub fn terrain_rle(&self) -> &[(u16, u8)] {
        &self.terrain_rle
    }

    pub fn opaque_cells(&self) -> &[(u16, u16)] {
        &self.opaque_cells
    }

    /// Decoded terrain, row-major from the south-west corner.
    pub fn terrain(&self) -> &[u8] {
        &self.terrain
    }

    /// Elevation tier for sight and uphill misses, zero off the map.
    #[inline]
    pub fn ground_tier(&self, at: Vec2) -> u8 {
        let axis = self.terrain_cells as usize;
        cell_xy(axis, at)
            .and_then(|(x, y)| self.terrain.get(y * axis + x))
            .map_or(0, |&cell| cell_tier(cell))
    }

    pub const fn catalogue(&self) -> Catalogue {
        self.catalogue
    }

    /// Whether the match honors cheat orders.
    pub const fn cheats(&self) -> bool {
        self.cheats
    }

    /// Whether neutral-item drops and crafting are enabled in this match.
    pub const fn neutral_items(&self) -> bool {
        self.neutral_items
    }
}

impl AsRef<MatchGeometry> for MatchGeometry {
    fn as_ref(&self) -> &Self {
        self
    }
}

/// Why the recorded match opener was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MatchInfoError {
    ZeroTickRate,
    UnsupportedMap(MapId),
    SeatCount(usize),
    DuplicatePickSlot(u8),
    PickSlotOutOfRange(u8),
    LimitExceeded {
        field: &'static str,
        actual: usize,
        limit: usize,
    },
    OtherCatalogue {
        told: u16,
    },
    ShopPastCatalogue(ItemId),
    UnknownRuleKinds {
        field: &'static str,
        bits: u16,
    },
    Stream(&'static str),
    RuleOutOfRange(crate::RuleBoundError),
    TerrainAxis(u32),
    ZeroTerrainRun(usize),
    TerrainCoverage {
        actual: u64,
        expected: u64,
    },
    OpaqueCellOutOfRange {
        x: u16,
        y: u16,
        cells: u32,
    },
    PositionOutOfMap {
        field: &'static str,
        index: usize,
        x_raw: i32,
        y_raw: i32,
        extent: RawExtent,
    },
    InvalidShop(&'static str),
}

impl fmt::Display for MatchInfoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroTickRate => f.write_str("MatchInfo.tick_rate must be positive"),
            Self::UnsupportedMap(map) => write!(f, "unsupported map id {}", map.0),
            Self::SeatCount(n) => {
                write!(f, "MatchInfo.picks has {n} seats; expected 1..={MAX_SEATS}")
            }
            Self::DuplicatePickSlot(slot) => write!(f, "MatchInfo.picks repeats SlotId({slot})"),
            Self::PickSlotOutOfRange(slot) => {
                write!(f, "MatchInfo.picks contains unsupported SlotId({slot})")
            }
            Self::LimitExceeded {
                field,
                actual,
                limit,
            } => write!(f, "{field} has {actual} entries; expected at most {limit}"),
            Self::OtherCatalogue { told } => write!(f, "unsupported MatchInfo.catalogue {told:?}"),
            Self::ShopPastCatalogue(item) => {
                write!(f, "MatchInfo.shop includes {item:?} beyond its catalogue")
            }
            Self::UnknownRuleKinds { field, bits } => {
                write!(f, "{field} names kinds there are none of: bits {bits:#x}")
            }
            Self::Stream(why) => f.write_str(why),
            Self::RuleOutOfRange(error) => fmt::Display::fmt(error, f),
            Self::TerrainAxis(cells) => write!(
                f,
                "MatchInfo.terrain_cells is {cells}; expected 1..={MAX_TERRAIN_AXIS}"
            ),
            Self::ZeroTerrainRun(index) => {
                write!(f, "MatchInfo.terrain_rle entry {index} has zero run length")
            }
            Self::TerrainCoverage { actual, expected } => write!(
                f,
                "MatchInfo.terrain_rle covers {actual} cells; expected {expected}"
            ),
            Self::OpaqueCellOutOfRange { x, y, cells } => write!(
                f,
                "MatchInfo.opaque_cells contains ({x}, {y}) outside {cells}x{cells} terrain"
            ),
            Self::PositionOutOfMap {
                field,
                index,
                x_raw,
                y_raw,
                extent,
            } => write!(
                f,
                "{field}[{index}] position raw ({x_raw}, {y_raw}) is outside {}..={}",
                extent.minimum(),
                extent.maximum()
            ),
            Self::InvalidShop(why) => write!(f, "MatchInfo.shop {why}"),
        }
    }
}

impl std::error::Error for MatchInfoError {}

/// The cell a position falls into, if it is on an `axis` by `axis` field.
pub fn cell_xy(axis: usize, position: Vec2) -> Option<(usize, usize)> {
    CellGrid::cell_of(position).filter(|&(x, y)| x < axis && y < axis)
}

/// Inclusive raw fixed-point bounds shared by both axes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RawExtent {
    minimum: i64,
    maximum: i64,
}

impl RawExtent {
    /// Raw coordinate bounds of the map.
    pub fn map(cells: u32) -> Self {
        Self {
            minimum: 0,
            maximum: map_maximum_raw(cells),
        }
    }

    /// Widens both ends by `units` whole world units.
    pub fn widened(self, units: i32) -> Self {
        let margin = i64::from(units) * i64::from(Fixed::ONE.raw);
        Self {
            minimum: self.minimum - margin,
            maximum: self.maximum + margin,
        }
    }

    fn contains(self, raw: i32) -> bool {
        (self.minimum..=self.maximum).contains(&i64::from(raw))
    }

    pub const fn minimum(self) -> i64 {
        self.minimum
    }

    pub const fn maximum(self) -> i64 {
        self.maximum
    }
}

/// The largest raw coordinate on a map of `cells` terrain cells a side.
/// Matches [`crate::clamp_to_map`] and [`crate::CellGrid::cell_of`], where the outer map edge
/// belongs to the last cell.
#[inline]
pub fn map_maximum_raw(cells: u32) -> i64 {
    i64::from(cells)
        .saturating_mul(i64::from(rules::GRID_CELL_SIZE))
        .saturating_mul(i64::from(Fixed::ONE.raw))
        .min(i64::from(i32::MAX))
}

/// Checks that each position lies in the given coordinate bounds.
pub fn validate_positions(
    field: &'static str,
    positions: impl IntoIterator<Item = Vec2>,
    extent: RawExtent,
) -> Result<(), MatchInfoError> {
    for (index, position) in positions.into_iter().enumerate() {
        if !extent.contains(position.x.raw) || !extent.contains(position.y.raw) {
            return Err(MatchInfoError::PositionOutOfMap {
                field,
                index,
                x_raw: position.x.raw,
                y_raw: position.y.raw,
                extent,
            });
        }
    }
    Ok(())
}

/// Fails when `actual` of a bounded field exceeds its `limit`.
pub fn check_limit(field: &'static str, actual: usize, limit: usize) -> Result<(), MatchInfoError> {
    if actual > limit {
        return Err(MatchInfoError::LimitExceeded {
            field,
            actual,
            limit,
        });
    }
    Ok(())
}

fn validate_picks(picks: &[Pick]) -> Result<(), MatchInfoError> {
    for (index, pick) in picks.iter().enumerate() {
        if usize::from(pick.slot.index()) >= MAX_SEATS {
            return Err(MatchInfoError::PickSlotOutOfRange(pick.slot.index()));
        }
        if picks[..index].iter().any(|other| other.slot == pick.slot) {
            return Err(MatchInfoError::DuplicatePickSlot(pick.slot.index()));
        }
    }
    Ok(())
}

fn validate_static_inputs(
    info: &MatchInfo,
    rate: TickRate,
) -> Result<(Catalogue, rules::MatchSchedule), MatchInfoError> {
    check_limit("MatchInfo.trees", info.trees.len(), MAX_STATIC_TREES)?;
    check_limit(
        "MatchInfo.terrain_rle",
        info.terrain_rle.len(),
        MAX_TERRAIN_RUNS,
    )?;
    check_limit(
        "MatchInfo.opaque_cells",
        info.opaque_cells.len(),
        MAX_OPAQUE_CELLS,
    )?;
    check_limit("MatchInfo.shop", info.shop.len(), MAX_SHOP_ITEMS)?;
    validate_shop_zones(info)?;
    let catalogue =
        crate::Catalogue::first(info.catalogue).ok_or(MatchInfoError::OtherCatalogue {
            told: info.catalogue,
        })?;
    if let Some(entry) = info.shop.iter().find(|entry| !catalogue.holds(entry.id)) {
        return Err(MatchInfoError::ShopPastCatalogue(entry.id));
    }
    for (field, valid, bits) in [
        (
            "MatchInfo.rules.wave_lanes",
            info.rules.wave_lanes.is_valid(),
            info.rules.wave_lanes.bits,
        ),
        (
            "MatchInfo.rules.objectives",
            info.rules.objectives.is_valid(),
            info.rules.objectives.bits,
        ),
        (
            "MatchInfo.rules.runes",
            info.rules.runes.is_valid(),
            info.rules.runes.bits,
        ),
    ] {
        if !valid {
            return Err(MatchInfoError::UnknownRuleKinds { field, bits });
        }
    }
    let map = crate::map_of(info.map);
    if !info
        .rules
        .wave_lanes
        .without(map.playable_lanes())
        .is_empty()
    {
        return Err(MatchInfoError::Stream(
            "match rules name wave lanes absent from the map",
        ));
    }
    let schedule =
        rules::MatchSchedule::new(&info.rules, rate).map_err(MatchInfoError::RuleOutOfRange)?;
    if info.terrain_cells == 0 || info.terrain_cells > MAX_TERRAIN_AXIS {
        return Err(MatchInfoError::TerrainAxis(info.terrain_cells));
    }
    if let Some(index) = info.terrain_rle.iter().position(|(run, _)| *run == 0) {
        return Err(MatchInfoError::ZeroTerrainRun(index));
    }
    let expected = u64::from(info.terrain_cells) * u64::from(info.terrain_cells);
    let actual = info
        .terrain_rle
        .iter()
        .fold(0u64, |sum, (run, _)| sum.saturating_add(u64::from(*run)));
    if actual != expected {
        return Err(MatchInfoError::TerrainCoverage { actual, expected });
    }
    for &(x, y) in &info.opaque_cells {
        if u32::from(x) >= info.terrain_cells || u32::from(y) >= info.terrain_cells {
            return Err(MatchInfoError::OpaqueCellOutOfRange {
                x,
                y,
                cells: info.terrain_cells,
            });
        }
    }
    validate_positions(
        "MatchInfo.trees",
        info.trees.iter().copied(),
        RawExtent::map(info.terrain_cells),
    )?;
    for entry in &info.shop {
        check_limit(
            "ShopEntry.components",
            entry.components.len(),
            MAX_SHOP_COMPONENTS,
        )?;
        check_limit(
            "ShopEntry.alternatives",
            entry.alternatives.len(),
            MAX_SHOP_RECIPES,
        )?;
        for parts in &entry.alternatives {
            check_limit(
                "ShopEntry.alternatives parts",
                parts.len(),
                MAX_SHOP_COMPONENTS,
            )?;
        }
    }
    validate_recipes(&info.shop)?;
    Ok((catalogue, schedule))
}

fn validate_shop_zones(info: &MatchInfo) -> Result<(), MatchInfoError> {
    check_limit(
        "MatchInfo.secret_shops",
        info.secret_shops.len(),
        dotaoss_proto::MAX_SECRET_SHOPS,
    )?;
    for shop in &info.secret_shops {
        check_limit(
            "ShopZoneView.corners",
            shop.corners.len(),
            dotaoss_proto::MAX_SHOP_ZONE_CORNERS,
        )?;
        validate_positions(
            "ShopZoneView.pos",
            [shop.pos],
            RawExtent::map(info.terrain_cells),
        )?;
        validate_positions(
            "ShopZoneView.corners",
            shop.corners.iter().copied(),
            RawExtent::map(info.terrain_cells),
        )?;
        if !crate::shop_zone_is_convex(&shop.corners) {
            return Err(MatchInfoError::Stream(
                "shop zone must be a convex counter-clockwise polygon",
            ));
        }
        if !crate::shop_zone_touches(&shop.corners, shop.pos, Fixed::ZERO) {
            return Err(MatchInfoError::Stream(
                "shopkeeper must be inside its shop zone",
            ));
        }
    }
    Ok(())
}

/// Every item once, every part of a recipe sold, no item built from itself,
/// and no recipe tree past [`MAX_RECIPE_TREE`]: a client lays a tree out
/// whole, and a shop of items each made of many of the next would make that
/// exponential.
fn validate_recipes(shop: &[ShopEntry]) -> Result<(), MatchInfoError> {
    if (1..shop.len()).any(|at| shop[..at].iter().any(|other| other.id == shop[at].id)) {
        return Err(MatchInfoError::InvalidShop("repeats an item"));
    }
    let mut colors = [0u8; MAX_SHOP_ITEMS];
    let mut trees = [0usize; MAX_SHOP_ITEMS];
    (0..shop.len()).try_for_each(|root| visit_recipes(shop, root, &mut colors, &mut trees))
}

/// Depth first over recipe parts, `colors` 1 on the path and 2 once done; the
/// depth is at most the shop's size. `trees` holds, once an item is done,
/// the items its first recipe lays out, itself included.
fn visit_recipes(
    shop: &[ShopEntry],
    at: usize,
    colors: &mut [u8],
    trees: &mut [usize],
) -> Result<(), MatchInfoError> {
    match colors[at] {
        1 => return Err(MatchInfoError::InvalidShop("has a cyclic recipe")),
        2 => return Ok(()),
        _ => {}
    }
    colors[at] = 1;
    let entry = &shop[at];
    let mut tree = 1;
    for (index, part) in entry
        .components
        .iter()
        .chain(entry.alternatives.iter().flatten())
        .enumerate()
    {
        let next = shop
            .iter()
            .position(|other| other.id == *part)
            .ok_or(MatchInfoError::InvalidShop("names a part it does not sell"))?;
        visit_recipes(shop, next, colors, trees)?;
        if index < entry.components.len() {
            tree += trees[next];
        }
        if tree > MAX_RECIPE_TREE {
            return Err(MatchInfoError::InvalidShop("has a recipe tree too large"));
        }
    }
    trees[at] = tree;
    colors[at] = 2;
    Ok(())
}

fn decode_terrain(info: &MatchInfo) -> Vec<u8> {
    let axis = info.terrain_cells as usize;
    let mut terrain = Vec::with_capacity(axis * axis);
    for &(run, cell) in &info.terrain_rle {
        terrain.resize(terrain.len() + usize::from(run), cell);
    }
    debug_assert_eq!(terrain.len(), axis * axis);
    terrain
}

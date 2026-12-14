//! Self-contained match geometry validation used when `dotaoss_replay` is not enabled.

use std::sync::Arc;

use dotaoss_core::{Catalogue, cell_tier, rules};
use dotaoss_proto::{Fixed, MatchInfo, Pick, ShopEntry, TickRate, Vec2};

use crate::limits::{
    MAX_OPAQUE_CELLS, MAX_RECIPE_TREE, MAX_SEATS, MAX_SHOP_COMPONENTS, MAX_SHOP_ITEMS,
    MAX_SHOP_RECIPES, MAX_STATIC_TREES, MAX_TERRAIN_AXIS, MAX_TERRAIN_RUNS,
};
use crate::match_static::{RawExtent, cell_xy, check_limit, validate_positions};
use crate::session::SessionError;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct MatchGeometry {
    schedule: rules::MatchSchedule,
    roster: Vec<Pick>,
    trees: Vec<Vec2>,
    terrain_cells: u32,
    terrain_rle: Vec<(u16, u8)>,
    opaque_cells: Vec<(u16, u16)>,
    terrain: Vec<u8>,
    catalogue: Catalogue,
}

impl MatchGeometry {
    pub(super) fn new(info: &MatchInfo) -> Result<Arc<Self>, SessionError> {
        let rate = info.tick_rate().map_err(|_| {
            if info.tick_rate == 0 {
                return SessionError::ZeroTickRate;
            }
            SessionError::RuleOutOfRange(dotaoss_core::RuleBoundError {
                field: "tick_rate",
                value: i64::from(info.tick_rate),
                min: i64::from(TickRate::MIN),
                max: i64::from(TickRate::MAX),
            })
        })?;
        dotaoss_core::validate_map_id(info.map)
            .map_err(|_| SessionError::UnsupportedMap(info.map))?;
        if info.picks.is_empty() || info.picks.len() > MAX_SEATS {
            return Err(SessionError::SeatCount(info.picks.len()));
        }
        validate_picks(&info.picks)?;
        let (catalogue, schedule) = validate_static_inputs(info, rate)?;
        let mut roster = info.picks.clone();
        roster.sort_by_key(|pick| pick.slot);
        Ok(Arc::new(Self {
            schedule,
            roster,
            trees: info.trees.clone(),
            terrain_cells: info.terrain_cells,
            terrain_rle: info.terrain_rle.clone(),
            opaque_cells: info.opaque_cells.clone(),
            terrain: decode_terrain(info),
            catalogue,
        }))
    }

    pub(super) const fn schedule(&self) -> rules::MatchSchedule {
        self.schedule
    }

    pub(super) fn roster(&self) -> &[Pick] {
        &self.roster
    }

    pub(super) fn trees(&self) -> &[Vec2] {
        &self.trees
    }

    pub(super) fn terrain_rle(&self) -> &[(u16, u8)] {
        &self.terrain_rle
    }

    pub(super) fn opaque_cells(&self) -> &[(u16, u16)] {
        &self.opaque_cells
    }

    pub(super) fn terrain(&self) -> &[u8] {
        &self.terrain
    }

    #[inline]
    pub(super) fn ground_tier(&self, at: Vec2) -> u8 {
        let axis = self.terrain_cells as usize;
        cell_xy(axis, at)
            .and_then(|(x, y)| self.terrain.get(y * axis + x))
            .map_or(0, |&cell| cell_tier(cell))
    }

    pub(super) const fn catalogue(&self) -> Catalogue {
        self.catalogue
    }
}

fn validate_picks(picks: &[Pick]) -> Result<(), SessionError> {
    for (index, pick) in picks.iter().enumerate() {
        if usize::from(pick.slot.0) >= MAX_SEATS {
            return Err(SessionError::PickSlotOutOfRange(pick.slot.0));
        }
        if picks[..index].iter().any(|other| other.slot == pick.slot) {
            return Err(SessionError::DuplicatePickSlot(pick.slot.0));
        }
    }
    Ok(())
}

fn validate_static_inputs(
    info: &MatchInfo,
    rate: TickRate,
) -> Result<(Catalogue, rules::MatchSchedule), SessionError> {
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
        dotaoss_core::Catalogue::agreeing(info.catalogue).ok_or(SessionError::OtherCatalogue {
            told: info.catalogue,
        })?;
    if let Some(entry) = info.shop.iter().find(|entry| !catalogue.holds(entry.id)) {
        return Err(SessionError::ShopPastCatalogue(entry.id));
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
            return Err(SessionError::UnknownRuleKinds { field, bits });
        }
    }
    let map = dotaoss_core::map_of(info.map);
    if !info
        .rules
        .wave_lanes
        .without(map.playable_lanes())
        .is_empty()
    {
        return Err(SessionError::Stream(
            "match rules name wave lanes absent from the map",
        ));
    }
    let schedule =
        rules::MatchSchedule::new(&info.rules, rate).map_err(SessionError::RuleOutOfRange)?;
    if info.terrain_cells == 0 || info.terrain_cells > MAX_TERRAIN_AXIS {
        return Err(SessionError::TerrainAxis(info.terrain_cells));
    }
    if let Some(index) = info.terrain_rle.iter().position(|(run, _)| *run == 0) {
        return Err(SessionError::ZeroTerrainRun(index));
    }
    let expected = u64::from(info.terrain_cells) * u64::from(info.terrain_cells);
    let actual = info
        .terrain_rle
        .iter()
        .fold(0u64, |sum, (run, _)| sum.saturating_add(u64::from(*run)));
    if actual != expected {
        return Err(SessionError::TerrainCoverage { actual, expected });
    }
    for &(x, y) in &info.opaque_cells {
        if u32::from(x) >= info.terrain_cells || u32::from(y) >= info.terrain_cells {
            return Err(SessionError::OpaqueCellOutOfRange {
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

fn validate_shop_zones(info: &MatchInfo) -> Result<(), SessionError> {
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
        if !dotaoss_core::shop_zone_is_convex(&shop.corners) {
            return Err(SessionError::Stream(
                "shop zone must be a convex counter-clockwise polygon",
            ));
        }
        if !dotaoss_core::shop_zone_touches(&shop.corners, shop.pos, Fixed::ZERO) {
            return Err(SessionError::Stream(
                "shopkeeper must be inside its shop zone",
            ));
        }
    }
    Ok(())
}

fn validate_recipes(shop: &[ShopEntry]) -> Result<(), SessionError> {
    if (1..shop.len()).any(|at| shop[..at].iter().any(|other| other.id == shop[at].id)) {
        return Err(SessionError::InvalidShop("repeats an item"));
    }
    let mut colors = [0u8; MAX_SHOP_ITEMS];
    let mut trees = [0usize; MAX_SHOP_ITEMS];
    (0..shop.len()).try_for_each(|root| visit_recipes(shop, root, &mut colors, &mut trees))
}

fn visit_recipes(
    shop: &[ShopEntry],
    at: usize,
    colors: &mut [u8],
    trees: &mut [usize],
) -> Result<(), SessionError> {
    match colors[at] {
        1 => return Err(SessionError::InvalidShop("has a cyclic recipe")),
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
            .ok_or(SessionError::InvalidShop("names a part it does not sell"))?;
        visit_recipes(shop, next, colors, trees)?;
        if index < entry.components.len() {
            tree += trees[next];
        }
        if tree > MAX_RECIPE_TREE {
            return Err(SessionError::InvalidShop("has a recipe tree too large"));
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

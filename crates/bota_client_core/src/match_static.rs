//! What a match tells once, at its start, and never changes.

use std::sync::Arc;

use bota_core::Catalogue;
use bota_proto::{
    ItemId, MapId, MatchInfo, MatchRules, ObjectiveSet, Pick, RuneSet, ShopEntry, ShopZoneView,
    SlotId, Team, TickMode, Vec2, WorldView,
};

use bota_replay::match_info::{MatchGeometry, MatchInfoError};
pub use bota_replay::match_info::{RawExtent, cell_xy, map_maximum_raw};

use crate::limits::MAX_SEATS;
use crate::session::SessionError;

/// The public terms of a match, without its identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MatchMetadata {
    pub map: MapId,
    /// Simulation ticks per second.
    pub tick_rate: u16,
    /// Ticks before game time zero.
    pub pregame_ticks: u32,
    /// Number of terrain cells on each map axis.
    pub terrain_cells: u32,
    pub mode: TickMode,
    pub seats: u8,
    /// Whether the match honours cheat orders.
    pub cheats: bool,
    /// Which of the map's objectives stand.
    pub objectives: ObjectiveSet,
    /// Which kinds of rune spawn.
    pub runes: RuneSet,
    pub universal_shop: bool,
    pub neutral_items: bool,
    /// Authoritative match rules layered on top of the map geometry.
    pub rules: MatchRules,
}

/// The validated, immutable inputs of a match: shared by every session of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchStatic {
    metadata: MatchMetadata,
    geometry: Arc<MatchGeometry>,
    tree_index: bota_core::TreeIndex,
    shop: Vec<ShopEntry>,
    secret_shops: Vec<ShopZoneView>,
    fountains: [Vec2; 2],
    shop_range: i32,
    easy_buy: bool,
    catalogue: Catalogue,
}

impl bota_core::ShopGeometry for MatchStatic {
    fn shop_fountains(&self) -> [Vec2; 2] {
        self.fountains
    }
    fn shop_range(&self) -> i32 {
        self.shop_range
    }
    fn easy_buy(&self) -> bool {
        self.easy_buy
    }
    fn secret_shop_corners(&self) -> impl Iterator<Item = &[Vec2]> {
        self.secret_shops.iter().map(|shop| shop.corners.as_slice())
    }
    /// The built-in map's: a match's map is one of them, by its id.
    fn home_shop_corners(&self) -> impl Iterator<Item = &[Vec2]> {
        bota_core::map_of(self.metadata.map)
            .home_shops
            .iter()
            .map(|zone| zone.corners)
    }
}

impl MatchStatic {
    /// Validates a match description and keeps what a client reads from it.
    pub fn new(info: &MatchInfo) -> Result<Arc<Self>, SessionError> {
        let geometry = MatchGeometry::new(info)?;
        Ok(Arc::new(Self {
            metadata: MatchMetadata {
                map: info.map,
                tick_rate: info.tick_rate,
                pregame_ticks: info.rules.pregame_ticks,
                terrain_cells: info.terrain_cells,
                mode: info.mode,
                seats: info.picks.len() as u8,
                cheats: info.cheats,
                objectives: info.rules.objectives,
                runes: info.rules.runes,
                universal_shop: info.rules.universal_shop,
                neutral_items: info.neutral_items,
                rules: info.rules,
            },
            catalogue: geometry.catalogue(),
            geometry,
            tree_index: bota_core::TreeIndex::new(&info.trees)
                .expect("validated static tree count"),
            shop: info.shop.clone(),
            secret_shops: info.secret_shops.clone(),
            fountains: info.fountains,
            shop_range: info.rules.shop_range,
            easy_buy: info.rules.easy_buy,
        }))
    }

    /// The match's public terms.
    #[inline]
    pub const fn metadata(&self) -> MatchMetadata {
        self.metadata
    }

    /// The validated geometry shared with a replay projector.
    pub const fn geometry(&self) -> &Arc<MatchGeometry> {
        &self.geometry
    }

    /// Every seat and its hero, sorted by slot.
    #[inline]
    pub fn roster(&self) -> &[Pick] {
        self.geometry.roster()
    }

    /// The pick of one seat.
    pub fn pick(&self, slot: SlotId) -> Option<&Pick> {
        self.roster()
            .binary_search_by_key(&slot, |pick| pick.slot)
            .ok()
            .map(|index| &self.roster()[index])
    }

    /// Hero creation adds a seat to the scoreboard of a cheat match without a pick.
    pub(crate) fn is_created_seat(&self, view: &WorldView, slot: SlotId) -> bool {
        self.metadata.cheats && self.pick(slot).is_none() && view.player(slot).is_some()
    }

    /// A bounded query over this map's public tree positions. Cuts are supplied from a seat's view.
    pub fn tree_query(&self, at: Vec2, radius: bota_proto::Fixed) -> crate::TreeQuery<'_> {
        crate::TreeQuery::new(&self.tree_index, at, radius)
    }

    /// Every tree the map starts with.
    #[inline]
    pub fn trees(&self) -> &[Vec2] {
        self.geometry.trees()
    }

    /// Run-length encoded terrain, as the server sent it.
    #[inline]
    pub fn terrain_rle(&self) -> &[(u16, u8)] {
        self.geometry.terrain_rle()
    }

    /// The terrain cells blocking sight regardless of elevation.
    #[inline]
    pub fn opaque_cells(&self) -> &[(u16, u16)] {
        self.geometry.opaque_cells()
    }

    /// The decoded terrain, row-major from the south-west corner.
    pub fn terrain(&self) -> &[u8] {
        self.geometry.terrain()
    }

    /// Everything the shop sells, as the match states it: derived from the rules'
    /// `bota_core::Catalogue::sold_items` of the match's catalogue, which are what this client
    /// prices and places by.
    pub fn shop(&self) -> &[ShopEntry] {
        &self.shop
    }

    pub fn secret_shops(&self) -> &[ShopZoneView] {
        &self.secret_shops
    }

    /// The items the match plays with: no item past it is sold or offered.
    pub const fn catalogue(&self) -> Catalogue {
        self.catalogue
    }

    /// What the shop sells under `id`.
    pub fn entry(&self, id: ItemId) -> Option<&ShopEntry> {
        self.shop.iter().find(|entry| entry.id == id)
    }

    /// Fountain of each team, Radiant then Dire.
    pub const fn fountains(&self) -> [Vec2; 2] {
        self.fountains
    }

    /// How close to its own fountain a hero counts as standing in the home shop.
    pub const fn shop_range(&self) -> i32 {
        self.shop_range
    }

    /// The terrain cell under a position, if it is on the map.
    #[inline]
    pub fn cell_of(&self, position: Vec2) -> Option<(usize, usize)> {
        cell_xy(self.metadata.terrain_cells as usize, position)
    }

    /// Elevation tier of the ground under a position, as the simulator ranks
    /// it for uphill misses; zero off the map.
    #[inline]
    pub fn ground_tier(&self, position: Vec2) -> u8 {
        self.geometry.ground_tier(position)
    }
}

impl AsRef<MatchGeometry> for MatchStatic {
    fn as_ref(&self) -> &MatchGeometry {
        &self.geometry
    }
}

pub(crate) fn validate_positions(
    field: &'static str,
    positions: impl IntoIterator<Item = Vec2>,
    extent: RawExtent,
) -> Result<(), SessionError> {
    bota_replay::match_info::validate_positions(field, positions, extent).map_err(Into::into)
}

/// Fails when `actual` of a bounded field exceeds its `limit`.
pub fn check_limit(field: &'static str, actual: usize, limit: usize) -> Result<(), SessionError> {
    bota_replay::match_info::check_limit(field, actual, limit).map_err(Into::into)
}

impl From<MatchInfoError> for SessionError {
    fn from(error: MatchInfoError) -> Self {
        match error {
            MatchInfoError::ZeroTickRate => Self::ZeroTickRate,
            MatchInfoError::UnsupportedMap(map) => Self::UnsupportedMap(map),
            MatchInfoError::SeatCount(count) => Self::SeatCount(count),
            MatchInfoError::DuplicatePickSlot(slot) => Self::DuplicatePickSlot(slot),
            MatchInfoError::PickSlotOutOfRange(slot) => Self::PickSlotOutOfRange(slot),
            MatchInfoError::LimitExceeded {
                field,
                actual,
                limit,
            } => Self::LimitExceeded {
                field,
                actual,
                limit,
            },
            MatchInfoError::OtherCatalogue { told } => Self::OtherCatalogue { told },
            MatchInfoError::ShopPastCatalogue(item) => Self::ShopPastCatalogue(item),
            MatchInfoError::UnknownRuleKinds { field, bits } => {
                Self::UnknownRuleKinds { field, bits }
            }
            MatchInfoError::Stream(why) => Self::Stream(why),
            MatchInfoError::RuleOutOfRange(error) => Self::RuleOutOfRange(error),
            MatchInfoError::TerrainAxis(cells) => Self::TerrainAxis(cells),
            MatchInfoError::ZeroTerrainRun(index) => Self::ZeroTerrainRun(index),
            MatchInfoError::TerrainCoverage { actual, expected } => {
                Self::TerrainCoverage { actual, expected }
            }
            MatchInfoError::OpaqueCellOutOfRange { x, y, cells } => {
                Self::OpaqueCellOutOfRange { x, y, cells }
            }
            MatchInfoError::PositionOutOfMap {
                field,
                index,
                x_raw,
                y_raw,
                extent,
            } => Self::PositionOutOfMap {
                field,
                index,
                x_raw,
                y_raw,
                extent,
            },
            MatchInfoError::InvalidShop(why) => Self::InvalidShop(why),
        }
    }
}

/// The own seat's team, from the roster: the seat must exist and be playable.
pub(crate) fn seat_team(
    statics: &MatchStatic,
    slot: SlotId,
    hero: Option<bota_proto::HeroId>,
) -> Result<Team, SessionError> {
    if usize::from(slot.0) >= MAX_SEATS {
        return Err(SessionError::OwnSlotOutOfRange(slot.0));
    }
    let own = statics
        .pick(slot)
        .ok_or(SessionError::MissingOwnPick(slot.0))?;
    if let Some(expected) = hero
        && own.hero != expected
    {
        return Err(SessionError::WrongOwnHero {
            actual: own.hero,
            expected,
        });
    }
    if !matches!(own.team, Team::Radiant | Team::Dire) {
        return Err(SessionError::InvalidOwnTeam(own.team));
    }
    Ok(own.team)
}

#[cfg(test)]
mod tests;

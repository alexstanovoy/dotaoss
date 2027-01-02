//! What a match tells once, at its start, and never changes.

use std::sync::Arc;

use dotaoss_core::{Catalogue, ShopEntry, ShopZone, rules};
use dotaoss_proto::{
    Fixed, ItemId, MapId, MatchInfo, MatchRules, ObjectiveSet, Pick, RuneSet, SlotId, Team,
    TickMode, Ticks, Vec2, WorldView,
};

use dotaoss_core::match_info::MatchGeometry;
pub use dotaoss_core::match_info::{MatchInfoError, RawExtent, cell_xy, map_maximum_raw};

use crate::limits::MAX_SEATS;
use crate::session::SessionError;

/// The public terms of a match, without its identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MatchMetadata {
    pub map: MapId,
    /// Simulation ticks per second.
    pub tick_rate: u16,
    /// Ticks before game time zero.
    pub pregame_ticks: Ticks,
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
    tree_index: dotaoss_core::TreeIndex,
}

impl dotaoss_core::ShopGeometry for MatchStatic {
    fn shop_fountains(&self) -> [Vec2; 2] {
        self.geometry.fountains()
    }
    fn shop_range(&self) -> i32 {
        self.metadata.rules.shop_range
    }
    fn easy_buy(&self) -> bool {
        self.metadata.rules.easy_buy
    }
    fn secret_shop_corners(&self) -> impl Iterator<Item = &[Vec2]> {
        self.geometry.secret_shops().iter().map(|shop| shop.corners)
    }
    /// The built-in map's: a match's map is one of them, by its id.
    fn home_shop_corners(&self) -> impl Iterator<Item = &[Vec2]> {
        dotaoss_core::map_of(self.metadata.map)
            .home_shops
            .iter()
            .map(|zone| zone.corners)
    }
}

impl MatchStatic {
    /// Validates a match description and keeps what a client reads from it.
    pub fn new(info: &MatchInfo) -> Result<Arc<Self>, SessionError> {
        let geometry = MatchGeometry::new(info)?;
        let tree_index = dotaoss_core::TreeIndex::new(geometry.trees()).ok_or(
            SessionError::Stream("static tree count exceeds index bound"),
        )?;
        Ok(Arc::new(Self {
            metadata: MatchMetadata {
                map: info.map,
                tick_rate: info.tick_rate,
                pregame_ticks: info.rules.pregame_ticks,
                terrain_cells: geometry.terrain_cells(),
                mode: info.mode,
                seats: info.picks.len() as u8,
                cheats: info.cheats,
                objectives: info.rules.objectives,
                runes: info.rules.runes,
                universal_shop: info.rules.universal_shop,
                neutral_items: info.neutral_items,
                rules: info.rules,
            },
            geometry,
            tree_index,
        }))
    }

    /// The match's public terms.
    #[inline]
    pub const fn metadata(&self) -> MatchMetadata {
        self.metadata
    }

    /// Validated game timing shared by live sessions and replay projection.
    pub fn schedule(&self) -> rules::MatchSchedule {
        self.geometry.schedule()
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
    pub fn tree_query(&self, at: Vec2, radius: dotaoss_proto::Fixed) -> crate::TreeQuery<'_> {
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
    /// `dotaoss_core::Catalogue::sold_items` of the match's catalogue, which are what this client
    /// prices and places by.
    pub fn shop(&self) -> &[ShopEntry] {
        self.geometry.shop()
    }

    pub fn secret_shops(&self) -> &[ShopZone] {
        self.geometry.secret_shops()
    }

    /// The items the match plays with: no item past it is sold or offered.
    pub fn catalogue(&self) -> Catalogue {
        self.geometry.catalogue()
    }

    /// What the shop sells under `id`.
    pub fn entry(&self, id: ItemId) -> Option<&ShopEntry> {
        self.geometry.shop().iter().find(|entry| entry.id == id)
    }

    /// Fountain of each team, Radiant then Dire.
    pub fn fountains(&self) -> [Vec2; 2] {
        self.geometry.fountains()
    }

    /// How close to its own fountain a hero counts as standing in the home shop.
    pub const fn shop_range(&self) -> i32 {
        self.metadata.rules.shop_range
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

    /// Whether `pos` is known walkable and clear of known standing trees and visible
    /// non-walkable structures using only client snapshot facts.
    pub fn stands_clear_known(&self, view: &WorldView, pos: Vec2) -> bool {
        self.stands_clear_parts(
            &view.felled_trees,
            view.planted_trees.iter().map(|tree| tree.pos),
            view.units.iter(),
            pos,
        )
    }

    /// Component-slice form of [`Self::stands_clear_known`] for callers that store
    /// snapshot views in split buffers.
    pub fn stands_clear_parts<'a>(
        &self,
        felled_trees: &[u32],
        planted_trees: impl IntoIterator<Item = Vec2>,
        units: impl IntoIterator<Item = &'a dotaoss_proto::UnitView>,
        pos: Vec2,
    ) -> bool {
        let Some((cx, cy)) = self.cell_of(pos) else {
            return false;
        };
        let cells = self.metadata.terrain_cells as usize;
        let Some(&terrain_cell) = self
            .terrain()
            .get(cy.saturating_mul(cells).saturating_add(cx))
        else {
            return false;
        };
        if !dotaoss_core::cell_is_walkable(terrain_cell) {
            return false;
        }
        let tree_radius = Fixed::from_int(rules::TREE_RADIUS);
        let reach = Fixed::from_int(rules::GRID_CELL_SIZE * 3);
        let originals = self.trees();
        if self
            .tree_query(pos, reach)
            .ids(felled_trees)
            .into_iter()
            .any(|id| {
                originals.get(id as usize).is_some_and(|&tree| {
                    pos.within(tree, tree_radius)
                        || dotaoss_core::tree_cells(tree).any(|cell| cell == (cx, cy))
                })
            })
        {
            return false;
        }
        if planted_trees
            .into_iter()
            .any(|tree| pos.within(tree, tree_radius) || self.cell_of(tree) == Some((cx, cy)))
        {
            return false;
        }
        !units.into_iter().any(|unit| {
            let kind = dotaoss_core::kind_def(unit.kind);
            unit.hp > 0
                && kind.structure
                && !kind.walkable
                && unit.collision > Fixed::ZERO
                && pos.within(unit.pos, unit.collision)
        })
    }
}

impl AsRef<MatchGeometry> for MatchStatic {
    fn as_ref(&self) -> &MatchGeometry {
        &self.geometry
    }
}

/// Fails when `actual` of a bounded field exceeds its `limit`.
pub fn check_limit(field: &'static str, actual: usize, limit: usize) -> Result<(), SessionError> {
    if actual > limit {
        return Err(SessionError::LimitExceeded {
            field,
            actual,
            limit,
        });
    }
    Ok(())
}

impl From<MatchInfoError> for SessionError {
    fn from(error: MatchInfoError) -> Self {
        Self::MatchInfo(error)
    }
}

/// The own seat's team, from the roster: the seat must exist and be playable.
pub(crate) fn seat_team(
    statics: &MatchStatic,
    slot: SlotId,
    hero: Option<dotaoss_proto::HeroId>,
) -> Result<Team, SessionError> {
    if usize::from(slot.index()) >= MAX_SEATS {
        return Err(SessionError::OwnSlotOutOfRange(slot.index()));
    }
    let own = statics
        .pick(slot)
        .ok_or(SessionError::MissingOwnPick(slot.index()))?;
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

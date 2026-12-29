//! The forest as it stands right now: what is down, and what has been put up.
//!
//! The map's own trees are named by their place in [`tree_positions`], which
//! never changes; a tree put up during a match is named by its planting order.
//!
//! Each side also keeps the forest as it last saw it: since 2014 Dota shows
//! no tree falling, growing back or put up where a side has no sight, so a
//! side's view of the forest changes only where it looks.
//!
//! [`tree_positions`]: crate::game::tree_positions

use std::sync::Arc;

use dotaoss_core::rules;
use dotaoss_proto::{PlantedTreeView, Team, TreeKind, Vec2};

use crate::engine::{Fnv, Specimen, StateHash};

/// One tree, whichever kind it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub enum Tree {
    /// One of the map's own, by its place in the map's list.
    #[state_hash(tag = 0)]
    Rooted(usize),
    /// One put up during the match, by its stable planting order.
    #[state_hash(tag = 1)]
    Planted(u32),
}

/// A tree put up during the match.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Planted {
    pub id: u32,
    pub at: Vec2,
    pub kind: TreeKind,
    ironwood: bool,
    /// The tick it goes on its own.
    pub until: u32,
    pub owner: Option<crate::game::Entity>,
}

impl Planted {
    pub const fn is_ironwood(&self) -> bool {
        self.ironwood
    }
}

/// Every tree of a match and what has become of it.
#[derive(Clone, Debug, Default, PartialEq, Eq, StateHash)]
pub struct Forest {
    /// Where each of the map's trees stands, by index.
    #[state_hash(skip = "fixed by the map")]
    spots: Arc<[Vec2]>,
    /// Immutable x-sorted indexes for bounded queries around forced movement.
    #[state_hash(skip = "fixed by the map")]
    root_order: Arc<[u32]>,
    /// The tick each of the map's trees comes back. Zero for one standing.
    back: Vec<u32>,
    /// Every one of the map's trees that is down, by index, ascending.
    down: Vec<u32>,
    /// What has been put up and not yet gone.
    planted: Vec<Planted>,
    #[state_hash(skip = "a serial number")]
    next_planted_id: u32,
    /// The forest as each side last saw it: Radiant's, then Dire's.
    known: [KnownForest; 2],
}

/// The forest as one side last saw it.
#[derive(Clone, Debug, Default, PartialEq, Eq, StateHash, Specimen)]
pub struct KnownForest {
    #[state_hash(skip = "viewer-local labels never affect gameplay")]
    next_planted_id: u32,
    /// The map's trees it saw down and has not seen stand again, by index,
    /// ascending.
    pub down: Vec<u32>,
    /// Where the trees it saw put up stand, until it sees them gone, in the
    /// order it first saw them.
    pub planted: Vec<Vec2>,
    pub planted_states: Vec<KnownPlantedTree>,
    /// Stable viewer-local IDs for open-ground Mischief tree disguises currently in sight,
    /// allocated from `next_planted_id`. Never included in `planted` (gameplay queries) or
    /// `StateHash`, and cleared immediately when sight of the disguised hero is lost.
    #[state_hash(skip = "viewer-local projection state never affects gameplay")]
    pub mischief_trees: Vec<(dotaoss_proto::EntityId, u32)>,
}

impl KnownForest {
    /// Next viewer-local planted-tree ID that will be allocated for this side.
    pub fn next_planted_id(&self) -> u32 {
        self.next_planted_id
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen)]
pub struct KnownPlantedTree {
    server_id: u32,
    pub view: PlantedTreeView,
}

// 99ca841a introduced viewer-local IDs. Hash the remembered source identity,
// position and kind, but never the snapshot label assigned by this viewer.
impl StateHash for KnownPlantedTree {
    fn state_hash(&self, fnv: &mut Fnv) {
        let Self {
            server_id,
            view: PlantedTreeView { id: _, pos, kind },
        } = self;
        server_id.state_hash(fnv);
        pos.state_hash(fnv);
        kind.state_hash(fnv);
    }
}

impl Forest {
    /// A map's forest with every tree of it standing, as both sides know.
    pub fn of(map: &dotaoss_core::MapDef, terrain: &crate::game::MapTerrain) -> Forest {
        let spots: Arc<[Vec2]> = crate::game::tree_positions(map, terrain).into();
        let mut order: Vec<u32> = (0..spots.len() as u32).collect();
        order.sort_unstable_by_key(|i| (spots[*i as usize].x.raw, spots[*i as usize].y.raw, *i));
        Forest {
            root_order: order.into(),
            back: vec![0; spots.len()],
            spots,
            down: Vec::new(),
            planted: Vec::new(),
            next_planted_id: 0,
            known: Default::default(),
        }
    }

    /// Where each of the map's own trees stands, by index.
    pub fn spots(&self) -> &[Vec2] {
        &self.spots
    }

    /// The forest as a side last saw it; nothing for the jungle, which is
    /// shown no forest.
    #[cfg(any(test, feature = "testing"))]
    pub fn test_bump_known_planted_ids(&mut self, delta: u32) {
        for known in &mut self.known {
            known.next_planted_id += delta;
            for tree in &mut known.planted_states {
                tree.view.id += delta;
            }
            for (_, id) in &mut known.mischief_trees {
                *id += delta;
            }
        }
    }

    pub fn known(&self, team: Team) -> Option<&KnownForest> {
        dotaoss_core::side_index(team).map(|side| &self.known[side])
    }

    /// Brings what a side knows of the forest in line with what it sees.
    pub fn learn(&mut self, team: Team, mut sees_cell: impl FnMut((usize, usize)) -> bool) {
        let Some(side) = dotaoss_core::side_index(team) else {
            return;
        };
        let known = &mut self.known[side];
        learn_rooted(&self.down, &mut known.down, |index| {
            dotaoss_core::disclosure::sees_rooted_tree(self.spots[index as usize], &mut sees_cell)
        });
        let mut sees_planted = |at| dotaoss_core::CellGrid::cell_of(at).is_some_and(&mut sees_cell);
        let planted = &self.planted;
        known.planted_states.retain(|tree| {
            planted.iter().any(|standing| standing.id == tree.server_id)
                || !sees_planted(tree.view.pos)
        });
        for tree in planted {
            if !known
                .planted_states
                .iter()
                .any(|known| known.server_id == tree.id)
                && sees_planted(tree.at)
            {
                let id = known.next_planted_id;
                known.next_planted_id = id
                    .checked_add(1)
                    .expect("viewer planted tree IDs exhausted");
                known.planted_states.push(KnownPlantedTree {
                    server_id: tree.id,
                    view: PlantedTreeView {
                        id,
                        pos: tree.at,
                        kind: tree.kind,
                    },
                });
            }
        }
        known.planted.clear();
        known
            .planted
            .extend(known.planted_states.iter().map(|tree| tree.view.pos));
    }

    /// Updates stable viewer-local IDs for open-ground Mischief tree disguises currently seen by
    /// `team`, allocating from `next_planted_id` so planting a real tree never shifts a fake tree's
    /// ID. Because a disguised hero is a living unit rather than a remembered map tree, losing
    /// sight drops the entry immediately and re-spotting him after fog assigns a fresh tree ID.
    pub fn learn_mischief_trees(&mut self, team: Team, visible_ids: &[dotaoss_proto::EntityId]) {
        let Some(side) = dotaoss_core::side_index(team) else {
            return;
        };
        let known = &mut self.known[side];
        known
            .mischief_trees
            .retain(|(entity, _)| visible_ids.contains(entity));
        for &entity in visible_ids {
            if !known
                .mischief_trees
                .iter()
                .any(|(known_id, _)| *known_id == entity)
            {
                let id = known.next_planted_id;
                known.next_planted_id = id
                    .checked_add(1)
                    .expect("viewer planted tree IDs exhausted");
                known.mischief_trees.push((entity, id));
            }
        }
    }

    /// Standing rooted trees in a square; the caller checks its precise shape.
    pub fn rooted_near(&self, at: Vec2, reach: i64) -> impl Iterator<Item = usize> + '_ {
        self.rooted_spots_near(at, reach)
            .filter(|&index| self.rooted_stands(index))
    }

    fn rooted_spots_near(&self, at: Vec2, reach: i64) -> impl Iterator<Item = usize> + '_ {
        let x = i64::from(at.x.raw);
        let y = i64::from(at.y.raw);
        let first = self
            .root_order
            .partition_point(|i| i64::from(self.spots[*i as usize].x.raw) < x - reach);
        self.root_order[first..]
            .iter()
            .copied()
            .take_while(move |i| i64::from(self.spots[*i as usize].x.raw) <= x + reach)
            .map(|i| i as usize)
            .filter(move |i| (i64::from(self.spots[*i].y.raw) - y).abs() <= reach)
    }

    pub fn rooted_stands(&self, index: usize) -> bool {
        self.back.get(index).is_some_and(|back| *back == 0)
    }

    /// Where every one of the map's trees still standing stands, in
    /// [`tree_positions`] order.
    ///
    /// [`tree_positions`]: crate::game::tree_positions
    pub fn rooted_standing(&self) -> impl Iterator<Item = Vec2> + '_ {
        self.spots
            .iter()
            .zip(&self.back)
            .filter(|(_, back)| **back == 0)
            .map(|(at, _)| *at)
    }

    /// Every one of the map's trees that is down, in order.
    pub fn felled(&self) -> impl Iterator<Item = u32> + '_ {
        self.down.iter().copied()
    }

    /// Every tree put up and still standing, in order.
    pub fn planted(&self) -> &[Planted] {
        &self.planted
    }

    /// Where a tree stands, or nothing if that tree does not.
    pub fn spot(&self, tree: Tree) -> Option<Vec2> {
        match tree {
            Tree::Rooted(index) => self.rooted_stands(index).then(|| self.spots[index]),
            Tree::Planted(id) => self
                .planted_index(id)
                .ok()
                .map(|index| self.planted[index].at),
        }
    }

    /// The standing tree nearest a spot, within a reach of it. One put up is
    /// taken before one of the map's own at the same distance, and of the
    /// map's own the first in [`tree_positions`] order.
    ///
    /// [`tree_positions`]: crate::game::tree_positions
    pub fn nearest(&self, at: Vec2, reach: dotaoss_proto::Fixed) -> Option<Tree> {
        self.nearest_in_area(at, at, reach)
    }

    pub fn nearest_in_area(
        &self,
        at: Vec2,
        center: Vec2,
        reach: dotaoss_proto::Fixed,
    ) -> Option<Tree> {
        let mut best: Option<(i64, Tree)> = None;
        for tree in &self.planted {
            let far = at.distance_squared(tree.at);
            if tree.at.within(center, reach) && best.is_none_or(|(b, _)| far < b) {
                best = Some((far, Tree::Planted(tree.id)));
            }
        }
        let rooted = self
            .rooted_near(center, i64::from(reach.raw))
            .filter(|&index| self.spots[index].within(center, reach))
            .map(|index| (at.distance_squared(self.spots[index]), index))
            .min();
        match (best, rooted) {
            (Some((planted, _)), Some((far, index))) if far < planted => Some(Tree::Rooted(index)),
            (None, Some((_, index))) => Some(Tree::Rooted(index)),
            _ => best.map(|(_, tree)| tree),
        }
    }

    /// Searches the side's remembered forest. A cast should not learn
    /// about a tree felled or planted in fog until the spot comes into view.
    pub fn nearest_known(
        &self,
        side: Team,
        at: Vec2,
        reach: dotaoss_proto::Fixed,
    ) -> Option<(Vec2, Option<u32>)> {
        let known = self.known(side)?;
        let planted = known
            .planted
            .iter()
            .copied()
            .enumerate()
            .map(|(index, spot)| (spot, None, index));
        let rooted = self
            .rooted_spots_near(at, i64::from(reach.raw))
            .filter(|&index| known.down.binary_search(&(index as u32)).is_err())
            .map(|index| (self.spots[index], Some(index as u32), index));
        planted
            .chain(rooted)
            .filter(|(spot, _, _)| spot.within(at, reach))
            .min_by_key(|(spot, root, index)| (at.distance_squared(*spot), root.is_some(), *index))
            .map(|(spot, root, _)| (spot, root))
    }

    /// Takes a tree down. One of the map's own comes back in its own time; one
    /// put up does not come back at all.
    pub fn fell(&mut self, tree: Tree, now: u32) {
        match tree {
            Tree::Rooted(index) => {
                if let Some(back) = self.back.get_mut(index) {
                    let jitter_span = rules::TICKS_PER_SECOND;
                    let jitter = ((now.wrapping_mul(2_654_435_761)
                        ^ (index as u32).wrapping_mul(2_246_822_519))
                        % (2 * jitter_span + 1)) as i32
                        - jitter_span as i32;
                    *back = (now + rules::TREE_REGROW_TICKS)
                        .saturating_add_signed(jitter)
                        .max(now + 1);
                    if let Err(at) = self.down.binary_search(&(index as u32)) {
                        self.down.insert(at, index as u32);
                    }
                }
            }
            Tree::Planted(id) => {
                if let Ok(index) = self.planted_index(id) {
                    self.planted.remove(index);
                }
            }
        }
    }

    fn planted_index(&self, id: u32) -> Result<usize, usize> {
        self.planted.binary_search_by_key(&id, |tree| tree.id)
    }

    pub fn plant(&mut self, at: Vec2, until: u32) {
        self.plant_kind(at, until, TreeKind::Ordinary);
    }

    pub fn plant_kind(&mut self, at: Vec2, until: u32, kind: TreeKind) {
        self.plant_kind_owned(at, until, kind, None, false);
    }

    pub fn plant_owned(&mut self, at: Vec2, until: u32, owner: Option<crate::game::Entity>) {
        self.plant_kind_owned(at, until, TreeKind::Ordinary, owner, false);
    }

    pub fn plant_ironwood(&mut self, at: Vec2, until: u32) {
        self.plant_kind_owned(at, until, TreeKind::Ordinary, None, true);
    }

    /// Number of currently live planted trees in the forest.
    pub fn planted_count(&self) -> usize {
        self.planted.len()
    }

    pub fn is_ironwood(&self, tree: Tree) -> bool {
        match tree {
            Tree::Planted(id) => self
                .planted_index(id)
                .is_ok_and(|index| self.planted[index].ironwood),
            Tree::Rooted(_) => false,
        }
    }

    fn plant_kind_owned(
        &mut self,
        at: Vec2,
        until: u32,
        kind: TreeKind,
        owner: Option<crate::game::Entity>,
        ironwood: bool,
    ) {
        let id = self.next_planted_id;
        self.next_planted_id = id.checked_add(1).expect("planted tree IDs exhausted");
        self.planted.push(Planted {
            id,
            at,
            kind,
            ironwood,
            until,
            owner,
        });
    }

    pub fn remove_plantings_of(&mut self, owner: crate::game::Entity) -> bool {
        let before = self.planted.len();
        self.planted.retain(|tree| tree.owner != Some(owner));
        self.planted.len() != before
    }

    /// Brings back what has waited out its time with nobody standing by its
    /// spot (`crowded` asks of a map tree's spot; one due back while somebody
    /// is grows once they are gone), and takes away what has run out of it.
    /// Answers what changed.
    pub fn tick(&mut self, now: u32, crowded: impl Fn(Vec2) -> bool) -> ForestChange {
        let mut change = ForestChange::default();
        let (back, spots) = (&mut self.back, &self.spots);
        self.down.retain(|&index| {
            let back = &mut back[index as usize];
            if now >= *back && !crowded(spots[index as usize]) {
                *back = 0;
                change.grown.push(index);
            }
            *back > 0
        });
        self.planted.retain(|tree| {
            let stands = now < tree.until;
            if !stands {
                change.gone.push(tree.at);
            }
            stands
        });
        change
    }
}

/// What one tick of the forest changed.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ForestChange {
    /// The map's trees that grew back, by index, ascending.
    pub grown: Vec<u32>,
    /// Where the trees put up that ran out of their time stood.
    pub gone: Vec<Vec2>,
}

impl ForestChange {
    /// Whether anything stands or lies other than before.
    pub fn any(&self) -> bool {
        !self.grown.is_empty() || !self.gone.is_empty()
    }
}

/// The standing forest as something was last laid from it, so that laying
/// it again touches only the trees that came or went since.
#[derive(Clone, Debug, Default)]
pub struct ForestStamp {
    /// Whether each of the map's trees stood, by index; nothing until the
    /// stamp is first taken.
    rooted: Option<Vec<bool>>,
    /// Where the planted trees stood, sorted.
    planted: Vec<Vec2>,
    /// The map's trees that came or went at the last retake, by spot.
    changed_rooted: Vec<Vec2>,
    /// The planted trees that came or went at the last retake, by spot.
    changed_planted: Vec<Vec2>,
    /// Where the planted trees stand now, sorted: the next `planted`.
    standing_planted: Vec<Vec2>,
}

impl ForestStamp {
    /// Takes the forest as it stands now, answering where the map's trees
    /// and the planted trees that came or went since the last take stand
    /// (both empty when nothing did), or nothing when the stamp was never
    /// taken or was taken of another map's forest.
    pub fn retake(&mut self, forest: &Forest) -> Option<(&[Vec2], &[Vec2])> {
        self.changed_rooted.clear();
        self.changed_planted.clear();
        let mut standing = std::mem::take(&mut self.standing_planted);
        standing.clear();
        standing.extend(forest.planted.iter().map(|tree| tree.at));
        standing.sort_unstable();
        let before = std::mem::replace(&mut self.planted, standing);
        self.standing_planted = before;
        let known = match &mut self.rooted {
            Some(stood) if stood.len() == forest.spots.len() => {
                for ((stood, back), at) in stood.iter_mut().zip(&forest.back).zip(&*forest.spots) {
                    if *stood != (*back == 0) {
                        *stood = *back == 0;
                        self.changed_rooted.push(*at);
                    }
                }
                true
            }
            _ => {
                self.rooted = Some(forest.back.iter().map(|back| *back == 0).collect());
                false
            }
        };
        if !known {
            return None;
        }
        symmetric_difference(
            &self.standing_planted,
            &self.planted,
            &mut self.changed_planted,
        );
        Some((&self.changed_rooted, &self.changed_planted))
    }
}

/// What lies in one of two sorted lists and not the other, counting
/// repeats: a spot two trees stood on changes when one of them goes.
fn symmetric_difference(old: &[Vec2], new: &[Vec2], out: &mut Vec<Vec2>) {
    let (mut i, mut j) = (0, 0);
    while i < old.len() || j < new.len() {
        match (old.get(i), new.get(j)) {
            (Some(a), Some(b)) if a == b => {
                i += 1;
                j += 1;
            }
            (Some(a), Some(b)) if a < b => {
                out.push(*a);
                i += 1;
            }
            (Some(_), Some(b)) | (None, Some(b)) => {
                out.push(*b);
                j += 1;
            }
            (Some(a), None) => {
                out.push(*a);
                i += 1;
            }
            (None, None) => break,
        }
    }
}

/// Every map tree on which what stands and what a side knows differ, with
/// whether it is down: the indices in one of two ascending lists and not
/// the other, ascending.
fn learn_rooted(truth: &[u32], known: &mut Vec<u32>, mut sees: impl FnMut(u32) -> bool) {
    let (mut actual, mut observed) = (0, 0);
    loop {
        match (truth.get(actual).copied(), known.get(observed).copied()) {
            (Some(a), Some(b)) if a == b => {
                actual += 1;
                observed += 1;
            }
            (Some(a), Some(b)) if a < b => {
                actual += 1;
                if sees(a) {
                    known.insert(observed, a);
                    observed += 1;
                }
            }
            (_, Some(b)) if sees(b) => {
                known.remove(observed);
            }
            (_, Some(_)) => observed += 1,
            (None, None) => break,
            (Some(a), None) => {
                actual += 1;
                if sees(a) {
                    known.push(a);
                    observed += 1;
                }
            }
        }
    }
}

impl StateHash for Planted {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.id.state_hash(fnv);
        self.kind.state_hash(fnv);
        self.at.state_hash(fnv);
        self.until.state_hash(fnv);
        if self.ironwood {
            fnv.u8(0x72);
        }
        if let Some(owner) = self.owner {
            fnv.u8(0x70);
            owner.state_hash(fnv);
        }
    }
}
#[cfg(any(test, feature = "testing"))]
impl crate::engine::Specimen for Planted {
    fn low() -> Self {
        Self {
            id: 0,
            kind: TreeKind::Ordinary,
            ironwood: false,
            at: Vec2::ZERO,
            until: 0,
            owner: None,
        }
    }

    fn high() -> Self {
        Self {
            id: 1,
            kind: TreeKind::Acorn,
            ironwood: true,
            at: Vec2::from_ints(1, 2),
            until: 3,
            owner: Some(crate::engine::Specimen::high()),
        }
    }
}

/// The map's own trees stand where the map has them, whatever happens, so their places are left out.
#[cfg(any(test, feature = "testing"))]
impl crate::engine::Specimen for Forest {
    fn low() -> Self {
        Forest::default()
    }

    fn high() -> Self {
        Forest {
            spots: Arc::default(),
            root_order: Arc::default(),
            back: crate::engine::Specimen::high(),
            down: crate::engine::Specimen::high(),
            planted: crate::engine::Specimen::high(),
            next_planted_id: 3,
            known: crate::engine::Specimen::high(),
        }
    }
}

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

use bota_core::rules;
use bota_proto::{Team, Vec2};

use crate::engine::{Fnv, StateHash, state_hash};

/// One tree, whichever kind it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tree {
    /// One of the map's own, by its place in the map's list.
    Rooted(usize),
    /// One put up during the match, by its stable planting order.
    Planted(u32),
}

/// A tree put up during the match.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Planted {
    pub id: u32,
    pub at: Vec2,
    /// The tick it goes on its own.
    pub until: u32,
    pub owner: Option<crate::game::Entity>,
}

/// Every tree of a match and what has become of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Forest {
    /// Where each of the map's trees stands, by index.
    spots: Arc<[Vec2]>,
    /// Immutable x-sorted indexes for bounded queries around forced movement.
    root_order: Arc<[u32]>,
    /// The tick each of the map's trees comes back. Zero for one standing.
    back: Vec<u32>,
    /// Every one of the map's trees that is down, by index, ascending.
    down: Vec<u32>,
    /// What has been put up and not yet gone.
    planted: Vec<Planted>,
    next_planted_id: u32,
    /// The forest as each side last saw it: Radiant's, then Dire's.
    known: [KnownForest; 2],
}

/// The forest as one side last saw it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KnownForest {
    /// The map's trees it saw down and has not seen stand again, by index,
    /// ascending.
    pub down: Vec<u32>,
    /// Where the trees it saw put up stand, until it sees them gone, in the
    /// order it first saw them.
    pub planted: Vec<Vec2>,
}

impl Forest {
    /// A map's forest with every tree of it standing, as both sides know.
    pub fn of(map: &bota_core::MapDef, terrain: &crate::game::MapTerrain) -> Forest {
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
    pub fn known(&self, team: Team) -> Option<&KnownForest> {
        bota_core::side_index(team).map(|side| &self.known[side])
    }

    /// Brings what a side knows of the forest in line with what stands,
    /// for every tree whose ground it sees: `sees_rooted` asks of a map
    /// tree's spot, `sees_planted` of a planted one's.
    pub fn learn(
        &mut self,
        team: Team,
        sees_rooted: impl Fn(Vec2) -> bool,
        sees_planted: impl Fn(Vec2) -> bool,
    ) {
        let Some(side) = bota_core::side_index(team) else {
            return;
        };
        let changed = differing(&self.down, &self.known[side].down)
            .filter(|&(index, _)| sees_rooted(self.spots[index as usize]))
            .collect::<Vec<_>>();
        let known = &mut self.known[side];
        for (index, down) in changed {
            match (known.down.binary_search(&index), down) {
                (Err(at), true) => known.down.insert(at, index),
                (Ok(at), false) => {
                    known.down.remove(at);
                }
                _ => {}
            }
        }
        let planted = &self.planted;
        known
            .planted
            .retain(|at| planted.iter().any(|tree| tree.at == *at) || !sees_planted(*at));
        for tree in planted {
            if !known.planted.contains(&tree.at) && sees_planted(tree.at) {
                known.planted.push(tree.at);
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
    /// taken before one of the map's own at the same distance.
    pub fn nearest(&self, at: Vec2, reach: bota_proto::Fixed) -> Option<Tree> {
        let mut best: Option<(i64, Tree)> = None;
        for tree in &self.planted {
            let far = at.distance_squared(tree.at);
            if tree.at.within(at, reach) && best.is_none_or(|(b, _)| far < b) {
                best = Some((far, Tree::Planted(tree.id)));
            }
        }
        for (index, &spot) in self.spots.iter().enumerate() {
            if !self.rooted_stands(index) || !spot.within(at, reach) {
                continue;
            }
            let far = at.distance_squared(spot);
            if best.is_none_or(|(b, _)| far < b) {
                best = Some((far, Tree::Rooted(index)));
            }
        }
        best.map(|(_, tree)| tree)
    }

    /// Searches the side's remembered forest. A cast should not learn
    /// about a tree felled or planted in fog until the spot comes into view.
    pub fn nearest_known(
        &self,
        side: Team,
        at: Vec2,
        reach: bota_proto::Fixed,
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
                    *back = now + rules::TREE_REGROW_TICKS;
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
        self.plant_owned(at, until, None);
    }

    pub(crate) fn plant_owned(&mut self, at: Vec2, until: u32, owner: Option<crate::game::Entity>) {
        let id = self.next_planted_id;
        self.next_planted_id = id.checked_add(1).expect("planted tree IDs exhausted");
        self.planted.push(Planted {
            id,
            at,
            until,
            owner,
        });
    }

    pub(crate) fn remove_plantings_of(&mut self, owner: crate::game::Entity) -> bool {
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

/// Every map tree on which what stands and what a side knows differ, with
/// whether it is down: the indices in one of two ascending lists and not
/// the other, ascending.
fn differing<'a>(truth: &'a [u32], known: &'a [u32]) -> impl Iterator<Item = (u32, bool)> + 'a {
    let (mut t, mut k) = (0, 0);
    std::iter::from_fn(move || {
        loop {
            match (truth.get(t), known.get(k)) {
                (Some(&a), Some(&b)) if a == b => {
                    t += 1;
                    k += 1;
                }
                (Some(&a), Some(&b)) if a < b => {
                    t += 1;
                    return Some((a, true));
                }
                (Some(_), Some(&b)) | (None, Some(&b)) => {
                    k += 1;
                    return Some((b, false));
                }
                (Some(&a), None) => {
                    t += 1;
                    return Some((a, true));
                }
                (None, None) => return None,
            }
        }
    })
}

impl StateHash for Planted {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.at.state_hash(fnv);
        self.until.state_hash(fnv);
        if let Some(owner) = self.owner {
            fnv.u8(0x70);
            owner.state_hash(fnv);
        }
    }
}
#[cfg(test)]
impl crate::engine::Specimen for Planted {
    fn low() -> Self {
        Self {
            id: 0,
            at: Vec2::ZERO,
            until: 0,
            owner: None,
        }
    }

    fn high() -> Self {
        Self {
            id: 1,
            at: Vec2::from_ints(1, 2),
            until: 3,
            owner: Some(crate::engine::Specimen::high()),
        }
    }
}

state_hash!(KnownForest { down, planted });

/// The map's own trees stand where the map has them, whatever happens, so their places are left out.
impl StateHash for Forest {
    fn state_hash(&self, fnv: &mut Fnv) {
        let Forest {
            spots: _,
            root_order: _,
            back,
            down,
            planted,
            next_planted_id: _,
            known,
        } = self;
        back.state_hash(fnv);
        down.state_hash(fnv);
        planted.state_hash(fnv);
        known.state_hash(fnv);
    }
}

#[cfg(test)]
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

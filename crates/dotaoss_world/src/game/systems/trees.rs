//! The forest through a match: a tree brought down and one grown back, each
//! told to the sides that see its spot.

use dotaoss_core::rules;
use dotaoss_proto::{EventKind, Fixed, Team, Vec2};

use crate::game::{Entity, Event, EventVisibility, Tree, World, wire_id};

impl World {
    /// Brings a standing tree down by a unit's hand: what it stopped is
    /// stopped no longer, and the sides that see its spot are told.
    pub fn fell_tree(&mut self, tree: Tree, by: Entity) {
        self.mark_changed();
        let Some(at) = self.trees.spot(tree) else {
            return;
        };
        self.trees.fell(tree, self.tick);
        self.lay_forest();
        self.events.push(Event::Fact {
            kind: EventKind::TreeFelled {
                at,
                by: Some(wire_id(by)),
            },
            visible_to: EventVisibility::of(
                self.can_see_point(Team::Radiant, at),
                self.can_see_point(Team::Dire, at),
            ),
            gold_hidden_from: None,
            source_told_to: self.who_may_name(Some(by)),
        });
        self.on_trees_felled_shredder(by, 1);
    }

    /// Fells a capsule of trees in one passability/vision update, returning how many trees fell.
    pub(crate) fn fell_trees_along(
        &mut self,
        from: Vec2,
        to: Vec2,
        radius: i32,
        by: Entity,
    ) -> usize {
        let middle = Vec2 {
            x: dotaoss_proto::Fixed {
                raw: ((i64::from(from.x.raw) + i64::from(to.x.raw)) / 2) as i32,
            },
            y: dotaoss_proto::Fixed {
                raw: ((i64::from(from.y.raw) + i64::from(to.y.raw)) / 2) as i32,
            },
        };
        let pad = i64::from(rules::units(radius).raw);
        let reach = pad
            + (i64::from(to.x.raw) - i64::from(from.x.raw))
                .abs()
                .max((i64::from(to.y.raw) - i64::from(from.y.raw)).abs())
                / 2
            + 1;
        self.fell_trees_struck(middle, reach, by, |at| {
            dotaoss_core::segment_distance_squared(at, from, to) <= pad * pad
        })
    }

    /// Fells every tree a body of hull `bound` at `at` touches: a tree fills the four cells about
    /// it, and the body the square of its hull.
    pub(super) fn fell_trees_under(&mut self, at: Vec2, bound: dotaoss_proto::Fixed, by: Entity) {
        let reach = i64::from((bound + rules::units(rules::TREE_RADIUS)).raw);
        let apart = |one: dotaoss_proto::Fixed, other: dotaoss_proto::Fixed| {
            (i64::from(one.raw) - i64::from(other.raw)).abs()
        };
        self.fell_trees_struck(at, reach, by, |tree| {
            apart(tree.x, at.x) <= reach && apart(tree.y, at.y) <= reach
        });
    }

    /// Fells the trees within `reach` (raw) of `middle` along each axis that are `struck`, in one
    /// passability/vision update, returning how many fell.
    fn fell_trees_struck(
        &mut self,
        middle: Vec2,
        reach: i64,
        by: Entity,
        struck: impl Fn(Vec2) -> bool,
    ) -> usize {
        let mut trees: Vec<(Tree, Vec2)> = self
            .trees
            .rooted_near(middle, reach)
            .filter_map(|i| {
                let at = self.trees.spots()[i];
                struck(at).then_some((Tree::Rooted(i), at))
            })
            .collect();
        trees.extend(
            self.trees
                .planted()
                .iter()
                .filter_map(|tree| struck(tree.at).then_some((Tree::Planted(tree.id), tree.at))),
        );
        if trees.is_empty() {
            return 0;
        }
        let count = trees.len();
        for (tree, at) in trees {
            self.trees.fell(tree, self.tick);
            self.events.push(Event::Fact {
                kind: EventKind::TreeFelled {
                    at,
                    by: Some(wire_id(by)),
                },
                visible_to: EventVisibility::of(
                    self.can_see_point(Team::Radiant, at),
                    self.can_see_point(Team::Dire, at),
                ),
                gold_hidden_from: None,
                source_told_to: self.who_may_name(Some(by)),
            });
        }
        self.lay_forest();
        self.on_trees_felled_shredder(by, count);
        count
    }

    /// Brings sight, the ground and every Eyes in the Forest in line with
    /// the forest after trees came or went: only about the trees that did.
    pub(crate) fn lay_forest(&mut self) {
        self.lay_sight_block();
        self.lay_passability();
        self.remove_eye_hosts();
        self.refresh_sight();
    }

    /// The forest's tick: the map's trees whose time is up grow back where
    /// no unit stands within [`rules::TREE_REGROW_CLEAR`], and the trees put
    /// up whose time is up go, each told to the sides that see its spot.
    pub(crate) fn tick_forest(&mut self) {
        let reach = rules::units(rules::TREE_REGROW_CLEAR);
        let (entities, transform, health, loot, rune, stats) = (
            &self.entities,
            &self.transform,
            &self.health,
            &self.loot,
            &self.rune,
            &self.stats,
        );
        let change = self.trees.tick(self.tick, |at| {
            entities.iter().any(|e| {
                !loot.contains(e)
                    && !rune.contains(e)
                    && health.get(e).is_some_and(|h| h.hp > Fixed::ZERO)
                    && !stats.get(e).is_some_and(|s| s.out_of_world)
                    && transform
                        .get(e)
                        .is_some_and(|placed| placed.pos.within(at, reach))
            })
        });
        if !change.any() {
            return;
        }
        self.lay_forest();
        let spots = self.trees.spots();
        let told = change
            .grown
            .iter()
            .map(|&index| EventKind::TreeGrew {
                at: spots[index as usize],
            })
            .chain(
                change
                    .gone
                    .iter()
                    .map(|&at| EventKind::TreeFelled { at, by: None }),
            )
            .collect::<Vec<_>>();
        for kind in told {
            let (EventKind::TreeGrew { at } | EventKind::TreeFelled { at, .. }) = kind else {
                continue;
            };
            self.events.push(Event::Fact {
                visible_to: self.who_sees_spot(at, Team::Neutral),
                kind,
                gold_hidden_from: None,
                source_told_to: EventVisibility::Everyone,
            });
        }
    }
}

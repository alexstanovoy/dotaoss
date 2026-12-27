//! The next stretch of a walk, Dota's short pather (Liquipedia,
//! *Pathfinding*): A* over where a body can be and when, round the ground and
//! the stationary bodies the walk is asked to keep off, which stand where
//! they are for the whole plan. Moving bodies are none of its business.
//!
//! A state is a spot, the way the body faces and the tick it is there. A
//! step of the search is a straight stretch along one of sixteen headings
//! or straight at the goal, the turn onto it paid for first in ticks stood
//! still, or the last stretch straight at the goal tick by tick. The cost is
//! time.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use dotaoss_core::{
    facing_gap, facing_towards, heading_of, isqrt64, move_towards, point_along, rules, stall_ticks,
};
use dotaoss_proto::{Angle, Fixed, Vec2};

use crate::game::Obstacles;

/// How many headings a stretch may be walked along.
const HEADINGS: u32 = 16;
/// Brads between two neighbouring headings.
const HEADING_BRADS: u32 = 65536 / HEADINGS;
/// The heading number a facing that is none of the sixteen is told apart by.
const ANY_HEADING: u32 = HEADINGS;
/// How far off the way to the goal a heading may point and still be
/// tried, in brads: five of the sixteen either way.
const SIDEWAYS_BRADS: u32 = 5 * HEADING_BRADS;
/// Ticks one stretch lasts.
const PRIM: u32 = rules::LOCAL_PRIM_TICKS;
/// Ticks a plan reaches, at most.
const HORIZON: u32 = rules::LOCAL_HORIZON_TICKS;

/// What a walk asks of the search.
#[derive(Clone, Copy, Debug)]
pub struct LocalAsk {
    /// Where the body stands.
    pub from: Vec2,
    /// The way it faces.
    pub facing: Angle,
    /// Where it is going.
    pub goal: Vec2,
    /// How near the goal is near enough.
    pub arrive: Fixed,
    /// Its collision size.
    pub radius: Fixed,
    /// How far it walks in a tick.
    pub step: Fixed,
    /// Brads it turns in a tick.
    pub turn_rate: u16,
}

/// One state of the search.
#[derive(Clone, Copy, Debug)]
struct Node {
    /// Where the body is.
    pos: Vec2,
    /// The way it faces there.
    facing: Angle,
    /// Which of the headings it faces, or [`ANY_HEADING`].
    heading: u32,
    /// Ticks from the start it is there at.
    t: u32,
    /// Turns taken on the way.
    turns: u32,
    /// The state it came from. `u32::MAX` for the start.
    parent: u32,
    /// Where the steps that got it here begin in the trail, and how many.
    trail: (u32, u32),
    /// How far the goal is, in raw units, less how near is near enough.
    far: i64,
    /// Ticks the goal is still away at best.
    left: u32,
}

#[derive(Clone, Copy, Default)]
struct SeenEntry {
    key: u64,
    value: u32,
    stamp: u32,
}

const _: () = assert!(core::mem::size_of::<SeenEntry>() == 16);

/// Fixed-width deterministic `u64 -> u32` lookup table for local pathfinding.
///
/// Uses fixed 64-bit Fibonacci mixing taking the top `log2(cap)` bits (identical on 64-bit native
/// and `wasm32`), never iterates, and clears in O(1) via generation stamps with zero steady-state
/// heap allocations.
#[derive(Clone, Default)]
struct SeenTable {
    entries: Vec<SeenEntry>,
    mask: usize,
    shift: u32,
    len: usize,
    epoch: u32,
}

impl SeenTable {
    #[inline]
    const fn slot(key: u64, shift: u32) -> usize {
        // Take the top `log2(cap)` bits of the Fibonacci product so high-bit key fields (e.g.
        // x-cell coordinates in bits 40+) spread across all slots at every table capacity.
        (key.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> shift) as usize
    }

    #[inline]
    fn clear(&mut self) {
        self.len = 0;
        self.epoch = self.epoch.wrapping_add(1);
        if self.epoch == 0 {
            self.reset_epoch();
        }
    }

    #[cold]
    #[inline(never)]
    fn reset_epoch(&mut self) {
        self.epoch = 1;
        for entry in &mut self.entries {
            entry.stamp = 0;
        }
    }

    #[inline]
    fn get(&self, key: u64) -> Option<u32> {
        if self.entries.is_empty() {
            return None;
        }
        let mut idx = Self::slot(key, self.shift);
        loop {
            let entry = self.entries[idx];
            if entry.stamp != self.epoch {
                return None;
            }
            if entry.key == key {
                return Some(entry.value);
            }
            idx = (idx + 1) & self.mask;
        }
    }

    #[inline]
    fn insert(&mut self, key: u64, value: u32) {
        if (self.len + 1) * 2 > self.entries.len() {
            self.grow();
        }
        let mut idx = Self::slot(key, self.shift);
        loop {
            let entry = &mut self.entries[idx];
            if entry.stamp != self.epoch {
                *entry = SeenEntry {
                    key,
                    value,
                    stamp: self.epoch,
                };
                self.len += 1;
                return;
            }
            if entry.key == key {
                entry.value = value;
                return;
            }
            idx = (idx + 1) & self.mask;
        }
    }

    #[cold]
    #[inline(never)]
    fn grow(&mut self) {
        let new_cap = if self.entries.is_empty() {
            64
        } else {
            self.entries.len() * 2
        };
        let new_mask = new_cap - 1;
        let new_shift = 64 - new_cap.trailing_zeros();
        let epoch = if self.epoch == 0 {
            self.epoch = 1;
            1
        } else {
            self.epoch
        };
        let mut next = vec![SeenEntry::default(); new_cap];
        for &entry in &self.entries {
            if entry.stamp != epoch {
                continue;
            }
            let mut idx = Self::slot(entry.key, new_shift);
            while next[idx].stamp == epoch {
                idx = (idx + 1) & new_mask;
            }
            next[idx] = entry;
        }
        self.entries = next;
        self.mask = new_mask;
        self.shift = new_shift;
    }
}

/// The scratch a local search works in, kept between searches.
#[derive(Clone, Default)]
pub struct LocalScratch {
    /// Every state made.
    nodes: Vec<Node>,
    /// The steps of every state, end to end.
    trail: Vec<Vec2>,
    /// The open list: cost plus the estimate left, how far the goal is,
    /// turns taken, the state.
    heap: BinaryHeap<Reverse<(u32, i64, u32, u32)>>,
    /// The best state at each spot, heading and stretch of time.
    seen: SeenTable,
    /// The offset of each tick of a stretch along each of the headings,
    /// heading by heading.
    offsets: Vec<Vec2>,
    /// The step per tick the offsets are laid for.
    offsets_step: Option<i32>,
    /// The steps of the stretch being tried.
    steps: Vec<Vec2>,
}

impl LocalScratch {
    /// Scratch that has searched nothing.
    pub fn new() -> LocalScratch {
        LocalScratch::default()
    }

    /// Forgets the last search and works out what every stretch tried in
    /// the next one reads: the offsets of every heading.
    fn prepare(&mut self, ask: &LocalAsk) {
        self.nodes.clear();
        self.trail.clear();
        self.heap.clear();
        self.seen.clear();
        if self.offsets_step != Some(ask.step.raw) {
            self.offsets.clear();
            for heading in 0..HEADINGS {
                let angle = Angle {
                    brads: (heading * HEADING_BRADS) as u16,
                };
                let towards = heading_of(angle);
                for k in 1..=PRIM {
                    self.offsets.push(point_along(
                        Vec2::ZERO,
                        towards,
                        Fixed {
                            raw: ask.step.raw.saturating_mul(k as i32),
                        },
                    ));
                }
            }
            debug_assert_eq!(self.offsets.len(), HEADINGS as usize * PRIM as usize);
            self.offsets_step = Some(ask.step.raw);
        }
    }
}

/// Where the body stands after each tick of the best stretch found, and
/// whether that gets it to the goal: there when a state gets there within
/// the horizon and the search budget, else as near as any state got. Empty
/// when nothing gets it anywhere; empty and there when it is there already
/// or cannot step.
#[cfg(any(
    feature = "bench",
    feature = "testing",
    feature = "unstable",
    feature = "test-support",
    test
))]
pub fn plan_local(ob: &Obstacles, ask: &LocalAsk, scratch: &mut LocalScratch) -> (Vec<Vec2>, bool) {
    let mut steps = Vec::new();
    let reached = plan_local_into(ob, ask, scratch, &mut steps);
    (steps, reached)
}

/// Lays a plan into a buffer retained by the caller.
pub fn plan_local_into(
    ob: &Obstacles,
    ask: &LocalAsk,
    scratch: &mut LocalScratch,
    steps: &mut Vec<Vec2>,
) -> bool {
    steps.clear();
    if ask.step.raw <= 0 || ask.from.within(ask.goal, ask.arrive) {
        return true;
    }
    // With the straight way to the goal clear, that is the shortest stretch:
    // the turn onto it stood through, then step by step at it.
    if ob.clear(ask.from, ask.goal, ask.radius) {
        return straight_at_goal(ask, steps);
    }
    scratch.prepare(ask);
    let (far, left) = goal_gap(ask, ask.from);
    let start = Node {
        pos: ask.from,
        facing: ask.facing,
        heading: heading_number(ask.facing),
        t: 0,
        turns: 0,
        parent: u32::MAX,
        trail: (0, 0),
        far,
        left,
    };
    scratch.nodes.push(start);
    scratch.seen.insert(key_of(&start), 0);
    scratch.heap.push(Reverse((start.left, start.far, 0, 0)));
    let mut best = (start.far, 0u32, 0u32);
    let mut expanded = 0;
    while let Some(Reverse((_, _, _, index))) = scratch.heap.pop() {
        let node = scratch.nodes[index as usize];
        if scratch.seen.get(key_of(&node)) != Some(index) {
            continue; // a way to the same state that was beaten since
        }
        if node.pos.within(ask.goal, ask.arrive) {
            walk_back(scratch, index, steps);
            return true;
        }
        if expanded >= rules::LOCAL_EXPANSIONS {
            break;
        }
        expanded += 1;
        if (node.far, node.t) < (best.0, best.1) {
            best = (node.far, node.t, index);
        }
        expand(ob, ask, scratch, index, node.pos);
    }
    // Short of the goal, a state is walked to only when it is at least two
    // steps nearer the goal than the start.
    let gained = start.far - best.0;
    if best.2 != 0 && gained >= i64::from(ask.step.raw) * 2 {
        walk_back(scratch, best.2, steps);
    }
    false
}

/// The plan of a walk straight at the goal over a clear way: the ticks the
/// turn onto it takes stood where the body is, then a step a tick until near
/// enough, at most the horizon.
fn straight_at_goal(ask: &LocalAsk, steps: &mut Vec<Vec2>) -> bool {
    let turn = stall_ticks(
        ask.facing,
        facing_towards(ask.from, ask.goal),
        ask.turn_rate,
    );
    steps.resize(turn.min(HORIZON) as usize, ask.from);
    let mut at = ask.from;
    while (steps.len() as u32) < HORIZON && !at.within(ask.goal, ask.arrive) {
        at = move_towards(at, ask.goal, ask.step);
        steps.push(at);
    }
    at.within(ask.goal, ask.arrive)
}

/// Tries every stretch out of one state: straight at the goal, and along each
/// heading within [`SIDEWAYS_BRADS`] of the goal.
fn expand(ob: &Obstacles, ask: &LocalAsk, scratch: &mut LocalScratch, index: u32, pos: Vec2) {
    try_straight_at_goal(ob, ask, scratch, index);
    let at_goal = facing_towards(pos, ask.goal);
    if heading_number(at_goal) == ANY_HEADING {
        try_heading(ob, ask, scratch, index, at_goal, ANY_HEADING);
    }
    for heading in 0..HEADINGS {
        let angle = Angle {
            brads: (heading * HEADING_BRADS) as u16,
        };
        if u32::from(facing_gap(angle, at_goal)) > SIDEWAYS_BRADS {
            continue;
        }
        try_heading(ob, ask, scratch, index, angle, heading);
    }
}

/// The last stretch: straight at the goal, tick by tick, until near enough,
/// when that takes no more than two stretches' worth of ticks.
fn try_straight_at_goal(ob: &Obstacles, ask: &LocalAsk, scratch: &mut LocalScratch, index: u32) {
    let node = scratch.nodes[index as usize];
    let most = i64::from(ask.step.raw) * i64::from(2 * PRIM);
    if node.far > most {
        return;
    }
    scratch.steps.clear();
    let mut at = node.pos;
    for _ in 0..2 * PRIM {
        at = move_towards(at, ask.goal, ask.step);
        scratch.steps.push(at);
        if at.within(ask.goal, ask.arrive) {
            break;
        }
    }
    if !at.within(ask.goal, ask.arrive) {
        return;
    }
    let angle = facing_towards(node.pos, at);
    let stall = stall_ticks(node.facing, angle, ask.turn_rate);
    let ticks = stall + scratch.steps.len() as u32;
    if node.t + ticks <= HORIZON
        && worth(scratch, at, ANY_HEADING, node.t + ticks)
        && ob.clear(node.pos, at, ask.radius)
    {
        let turned = facing_gap(node.facing, angle) > 0;
        add_stretch(ask, scratch, index, angle, ANY_HEADING, stall, turned);
    }
}

/// One stretch along a heading, the turn onto it stood through first: one
/// of the sixteen, or the way straight at the goal.
fn try_heading(
    ob: &Obstacles,
    ask: &LocalAsk,
    scratch: &mut LocalScratch,
    index: u32,
    angle: Angle,
    heading: u32,
) {
    let node = scratch.nodes[index as usize];
    let stall = stall_ticks(node.facing, angle, ask.turn_rate);
    let ticks = stall + PRIM;
    if node.t + ticks > HORIZON {
        return;
    }
    let towards = node.pos + heading_of(angle);
    let step_at = |k: u32| -> Vec2 {
        if heading < HEADINGS {
            node.pos + scratch.offsets[(heading * PRIM + k - 1) as usize]
        } else {
            point_along(
                node.pos,
                towards,
                Fixed {
                    raw: ask.step.raw.saturating_mul(k as i32),
                },
            )
        }
    };
    let end = step_at(PRIM);
    if !worth(scratch, end, heading, node.t + ticks) || !ob.clear(node.pos, end, ask.radius) {
        return;
    }
    scratch.steps.clear();
    scratch.steps.extend((1..=PRIM).map(step_at));
    let turned = facing_gap(node.facing, angle) > 0;
    add_stretch(ask, scratch, index, angle, heading, stall, turned);
}

/// Whether a state at a spot, heading and tick is one not got to sooner
/// already.
fn worth(scratch: &LocalScratch, pos: Vec2, heading: u32, t: u32) -> bool {
    let key = key_parts(pos, heading, t);
    scratch
        .seen
        .get(key)
        .is_none_or(|had| scratch.nodes[had as usize].t > t)
}

/// Adds the state the stretch in `scratch.steps` ends in.
fn add_stretch(
    ask: &LocalAsk,
    scratch: &mut LocalScratch,
    index: u32,
    facing: Angle,
    heading: u32,
    stall: u32,
    turned: bool,
) {
    let node = scratch.nodes[index as usize];
    let end = *scratch.steps.last().expect("a stretch has steps");
    let ticks = stall + scratch.steps.len() as u32;
    debug_assert!(node.t + ticks <= HORIZON);
    let (goal_far, left) = goal_gap(ask, end);
    let next = Node {
        pos: end,
        facing,
        heading,
        t: node.t + ticks,
        turns: node.turns + u32::from(turned),
        parent: index,
        trail: (scratch.trail.len() as u32, ticks),
        far: goal_far,
        left,
    };
    let at = scratch.nodes.len() as u32;
    for _ in 0..stall {
        scratch.trail.push(node.pos);
    }
    scratch.trail.extend_from_slice(&scratch.steps);
    scratch.nodes.push(next);
    scratch.seen.insert(key_of(&next), at);
    scratch
        .heap
        .push(Reverse((next.t + next.left, next.far, next.turns, at)));
}

/// The steps from the start to a state, in order.
fn walk_back(scratch: &LocalScratch, mut index: u32, steps: &mut Vec<Vec2>) {
    steps.resize(scratch.nodes[index as usize].t as usize, Vec2::ZERO);
    while index != u32::MAX {
        let node = &scratch.nodes[index as usize];
        let (from, len) = (node.trail.0 as usize, node.trail.1 as usize);
        let end = node.t as usize;
        steps[end - len..end].copy_from_slice(&scratch.trail[from..from + len]);
        index = node.parent;
    }
}

/// How far the goal is from a spot, less how near is near enough, in raw
/// units and never below zero, and the ticks that is at the least.
fn goal_gap(ask: &LocalAsk, at: Vec2) -> (i64, u32) {
    let far = (isqrt64(at.distance_squared(ask.goal)) - i64::from(ask.arrive.raw)).max(0);
    let step = i64::from(ask.step.raw);
    (far, ((far + step - 1) / step) as u32)
}

/// Which of the headings a facing is, or [`ANY_HEADING`] for none of them.
fn heading_number(facing: Angle) -> u32 {
    let brads = u32::from(facing.brads);
    match brads % HEADING_BRADS {
        0 => brads / HEADING_BRADS,
        _ => ANY_HEADING,
    }
}

/// The key two states are told apart by: the spot to
/// [`rules::LOCAL_KEY_CELL`], the heading and the stretch of time.
fn key_of(node: &Node) -> u64 {
    key_parts(node.pos, node.heading, node.t)
}

/// The key of a state at a spot, heading and tick: each pair of
/// neighbouring headings shares a key.
fn key_parts(pos: Vec2, heading: u32, t: u32) -> u64 {
    let cell = |v: Fixed| (v.to_int().max(0) / rules::LOCAL_KEY_CELL) as u64;
    (cell(pos.x) << 40) | (cell(pos.y) << 20) | (u64::from(heading / 2) << 8) | u64::from(t / PRIM)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn seen_table_top_bit_hash_spreads_high_bit_x_cells() {
        let mut table = SeenTable::default();
        table.grow();
        assert_eq!(table.entries.len(), 64);
        let slots: BTreeSet<usize> = (0..64)
            .map(|dx| {
                let key = key_parts(Vec2::from_ints(dx * rules::LOCAL_KEY_CELL, 4096), 0, 0);
                SeenTable::slot(key, table.shift)
            })
            .collect();
        assert!(
            slots.len() >= 40,
            "high-bit x-cell keys collapsed into {} slots at cap 64",
            slots.len()
        );
    }
}

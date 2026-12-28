//! Routes over the walking lattice: A* round what stands still, the corners
//! then drawn tight against what they round.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use dotaoss_core::{isqrt64, point_along, rules};
use dotaoss_proto::{Fixed, Team, Vec2};

use crate::game::{Clearance, Obstacles, clearance::PaddedCircle};

const NODES: usize = rules::WALK_CELLS;
const NODE_SIZE: i32 = rules::WALK_CELL_SIZE;
const STRAIGHT: u32 = 100;
const DIAGONAL: u32 = 141;

/// The common case fits on the stack. Larger crowds use the original circles
/// for the remainder so route searches never have to grow a buffer.
const PADDED_CIRCLES: usize = 64;

/// How many nodes out a node with room is looked for: the Dire ancient's
/// footprint, the steer margin and the widest marcher, in nodes, plus two.
const OPEN_SEARCH_NODES: i32 =
    (rules::DIRE_ANCIENT_COLLISION + rules::STEER_MARGIN + rules::WIDEST_MARCHER)
        / rules::WALK_CELL_SIZE
        + 2;

/// The index of a node in the planner's arrays.
fn idx(node: (usize, usize)) -> usize {
    node.1 * NODES + node.0
}

/// The node an offset away from another, while it lies on the lattice.
fn offset_node(node: (usize, usize), dx: i32, dy: i32) -> Option<(usize, usize)> {
    let x = usize::try_from(node.0 as i32 + dx).ok()?;
    let y = usize::try_from(node.1 as i32 + dy).ok()?;
    (x < NODES && y < NODES).then_some((x, y))
}

/// The room a route keeps for a body: its collision size and the margin.
pub fn plan_radius(collision: Fixed) -> Fixed {
    collision + rules::units(rules::STEER_MARGIN)
}

const FIT_OK: u32 = 1;
const FIT_KNOWN: u32 = 2;
const VISITED: u32 = 4;
const EPOCH_STEP: u32 = 8;
const EPOCH_MASK: u32 = !7;
const DIR_MASK: u32 = 0xF;
const DIR_SEED: u32 = 8;

/// What a search knows of one node, packed into 8 bytes (2.54 MiB per world).
#[derive(Clone, Copy)]
struct Node {
    /// Top 29 bits hold the search epoch (stepped by 8); low 3 bits hold
    /// `VISITED | FIT_KNOWN | FIT_OK`.
    state: u32,
    /// Top 28 bits hold `g`; low 4 bits hold the parent step index in
    /// [`NEIGHBOURS`] (`0..8`) or [`DIR_SEED`] (`8`) for a start seed.
    g_dir: u32,
}

const _: () = assert!(std::mem::size_of::<Node>() == 8);
// Worst-case path cost across every lattice node plus seed leg fits in the 28-bit `g` field.
const _: () = assert!((NODES * NODES) as u64 * (DIAGONAL as u64) + 10_000 < (1u64 << 28));

impl Node {
    /// A node no search has written. All-zero so fresh allocations stay zero-paged.
    const UNSEEN: Node = Node { state: 0, g_dir: 0 };

    #[inline]
    const fn is_visited(self, epoch: u32) -> bool {
        (self.state & (EPOCH_MASK | VISITED)) == (epoch | VISITED)
    }

    #[inline]
    const fn g(self) -> u32 {
        self.g_dir >> 4
    }

    #[inline]
    const fn dir(self) -> u32 {
        self.g_dir & DIR_MASK
    }

    #[inline]
    fn set_visit(&mut self, epoch: u32, g: u32, dir: u32) {
        debug_assert!(g < (1 << 28));
        debug_assert!(dir <= DIR_SEED);
        self.state = if (self.state & EPOCH_MASK) == epoch {
            self.state | VISITED
        } else {
            epoch | VISITED
        };
        self.g_dir = (g << 4) | dir;
    }

    #[inline]
    const fn fit_cached(self, epoch: u32) -> Option<bool> {
        if (self.state & (EPOCH_MASK | FIT_KNOWN)) == (epoch | FIT_KNOWN) {
            Some(self.state & FIT_OK != 0)
        } else {
            None
        }
    }

    #[inline]
    fn set_fit(&mut self, epoch: u32, ok: bool) {
        let base = if (self.state & EPOCH_MASK) == epoch {
            self.state & !FIT_OK
        } else {
            epoch
        };
        self.state = base | FIT_KNOWN | u32::from(ok);
    }
}

fn parent_of(index: usize, dir: u32) -> Option<usize> {
    if dir == DIR_SEED {
        return None;
    }
    let (dx, dy) = NEIGHBOURS[dir as usize];
    let x = (index % NODES) as i32 - dx;
    let y = (index / NODES) as i32 - dy;
    Some(y as usize * NODES + x as usize)
}

/// The scratch an A* search over the lattice works in, kept between
/// searches so none of them starts by clearing the whole map.
#[derive(Clone)]
pub struct Planner {
    /// What the searches know of each node, side by side: a search reads
    /// and writes a node's cost, parent and stamp together.
    nodes: Vec<Node>,
    /// The search running.
    epoch: u32,
    /// The open list (boxed so [`Planner`] stays 40 B inline on [`World`]).
    open: Box<OpenList>,
}

const _: () = assert!(std::mem::size_of::<Planner>() <= 40);

impl Default for Planner {
    fn default() -> Self {
        Planner::new()
    }
}

impl Planner {
    /// A planner that has searched nothing.
    pub fn new() -> Planner {
        Planner {
            nodes: vec![Node::UNSEEN; NODES * NODES],
            epoch: 0,
            open: Box::new(OpenList::new()),
        }
    }

    /// Current `u32` search epoch divided by its step (`EPOCH_STEP`), matching the number of A*
    /// searches run by this planner until the 29-bit epoch counter wraps back to `1` (after
    /// ~537 million searches).
    pub const fn searches(&self) -> u32 {
        self.epoch / EPOCH_STEP
    }

    /// A* over the lattice for a body of a collision size, returning the
    /// corners of the walk, the last of them where the walk ends: at `to`
    /// when it can be stood on and reached, else at the open spot nearest
    /// to it that can, on the walker's own side of whatever shuts it.
    ///
    /// The walk keeps [`plan_radius`] off everything, or only the body's
    /// own collision size when the margin shuts the walker in.
    ///
    /// Empty when the walk ends in the node the walker stands in or no node
    /// with room is found at either end. Diagonal steps never cut a blocked
    /// corner. Ties break on node index.
    pub fn find_path(
        &mut self,
        ob: &Obstacles,
        from: Vec2,
        to: Vec2,
        collision: Fixed,
    ) -> Vec<Vec2> {
        self.find_path_within(ob, from, to, collision, rules::PATH_EXPANSIONS)
    }

    /// [`Planner::find_path`] with its own budget of nodes to expand.
    pub fn find_path_within(
        &mut self,
        ob: &Obstacles,
        from: Vec2,
        to: Vec2,
        collision: Fixed,
        budget: u32,
    ) -> Vec<Vec2> {
        let mut corners = Vec::new();
        self.find_path_into(ob, from, to, collision, budget, &mut corners);
        corners
    }

    pub fn find_path_into(
        &mut self,
        ob: &Obstacles,
        from: Vec2,
        to: Vec2,
        collision: Fixed,
        budget: u32,
        spots: &mut Vec<Vec2>,
    ) {
        self.find_path_in_reach_into(ob, (from, to), Fixed::ZERO, collision, budget, spots);
    }

    /// A* over the lattice stopping at the shortest walkable path to any node within `reach`
    /// of `to` (or routing to `to` itself when `reach <= Fixed::ZERO` or no walkable node can
    /// stand inside `reach`).
    pub fn find_path_in_reach_into(
        &mut self,
        ob: &Obstacles,
        (from, to): (Vec2, Vec2),
        reach: Fixed,
        collision: Fixed,
        budget: u32,
        spots: &mut Vec<Vec2>,
    ) {
        if self.walk_keeping(
            ob,
            (from, to),
            reach,
            (plan_radius(collision), collision),
            budget,
            spots,
        ) {
            self.walk_keeping(ob, (from, to), reach, (collision, collision), budget, spots);
        }
    }

    /// The corners of a walk that keeps a room off everything, as
    /// [`Planner::find_path`] answers them, and whether the room shuts the
    /// walker in: no node with room at either end, or every node got to
    /// expanded within the budget and none of them the goal.
    ///
    /// The walk sets out from where the body (of collision size `body`)
    /// stands to a node it gets to in a straight line: the nearest with
    /// room, and any other with room about the node it stands in. A node
    /// with room beyond a row of trees is no start for one standing between
    /// them, and one standing in a gap between two trees steps straight
    /// out of it, whichever way the lattice's steps would leave it.
    fn walk_keeping(
        &mut self,
        ob: &Obstacles,
        (from, to): (Vec2, Vec2),
        reach: Fixed,
        (room, body): (Fixed, Fixed),
        budget: u32,
        spots: &mut Vec<Vec2>,
    ) -> bool {
        spots.clear();
        let (Some(stands), Some(asked)) = (Clearance::node_of(from), Clearance::node_of(to)) else {
            return false;
        };
        let reached = |node| ob.clear(from, Clearance::node_center(node), body);
        let Some(start) = nearest_node(ob, stands, room, reached) else {
            return true;
        };
        let use_range = reach > rules::units(NODE_SIZE) && {
            ob.fits(asked, room)
                || routable_node(ob, asked, room).is_some_and(|closest| {
                    Clearance::node_center(closest).within(to, reach + rules::units(NODE_SIZE))
                })
                || reach > rules::units(OPEN_SEARCH_NODES * NODE_SIZE)
        };
        let search_goal = if use_range {
            SearchGoal::Within { target: to, reach }
        } else {
            let Some(goal) = goal_node(ob, asked, to, from, start, room) else {
                return true;
            };
            if start == goal {
                return !ob.fits(asked, room) && ob.fits(asked, body);
            }
            SearchGoal::Node(goal)
        };
        let mut seeds = [start; NEIGHBOURS.len() + 1];
        let mut count = 1;
        for (dx, dy) in NEIGHBOURS {
            if let Some(near) = offset_node(stands, dx, dy)
                .filter(|&near| near != start && ob.fits(near, room) && reached(near))
            {
                seeds[count] = near;
                count += 1;
            }
        }
        let (end, shut) = self.search(ob, from, &seeds[..count], search_goal, room, budget);
        if end == idx(start) {
            if use_range && search_goal.reached(start) {
                let spot = straight_reach_stop(ob, from, to, reach, room)
                    .unwrap_or_else(|| Clearance::node_center(start));
                spots.push(spot);
                return false;
            }
            return shut;
        }
        let end_node = (end % NODES, end / NODES);
        self.corners(end, spots);
        if use_range {
            pull_string(ob, from, spots, room);
            tighten(ob, from, spots, room);
            pull_string(ob, from, spots, room);
            if search_goal.reached(end_node) {
                let prev = if spots.len() >= 2 {
                    spots[spots.len() - 2]
                } else {
                    from
                };
                if let Some(stop) = straight_reach_stop(ob, prev, to, reach, room) {
                    *spots.last_mut().expect("the end is kept") = stop;
                }
            } else if end_node == asked || ob.clear(Clearance::node_center(end_node), to, room) {
                *spots.last_mut().expect("the end is kept") = to;
            }
        } else {
            // The walk ends on the asked spot when its node was reached or
            // the last node has a straight line to it. The spot may be
            // standable even when the centre of its node is not.
            if end_node == asked || ob.clear(Clearance::node_center(end_node), to, room) {
                *spots.last_mut().expect("the end is kept") = to;
            }
            pull_string(ob, from, spots, room);
            tighten(ob, from, spots, room);
            pull_string(ob, from, spots, room);
        }
        shut
    }

    /// Runs A* from where a body stands, through the nodes it sets out from
    /// (each at the cost of the straight way to it), towards `goal` within a
    /// budget of nodes to expand, and answers the node the walk ends in: the
    /// goal when it was got to within the budget, else the node got to that
    /// lies nearest it. Ties break on node index. Answers too whether every
    /// node got to was expanded within the budget without getting to the goal.
    fn search(
        &mut self,
        ob: &Obstacles,
        from: Vec2,
        seeds: &[(usize, usize)],
        goal: SearchGoal,
        room: Fixed,
        budget: u32,
    ) -> (usize, bool) {
        self.epoch = self.epoch.wrapping_add(EPOCH_STEP);
        if self.epoch == 0 {
            self.nodes.fill(Node::UNSEEN);
            self.epoch = EPOCH_STEP;
        }
        let epoch = self.epoch;
        self.open.clear();
        let mut nearest = (u32::MAX, idx(seeds[0]));
        for &seed in seeds {
            let i = idx(seed);
            let leg = isqrt64(from.distance_squared(Clearance::node_center(seed)));
            let g = (leg * i64::from(STRAIGHT) / i64::from(rules::units(NODE_SIZE).raw)) as u32;
            if self.nodes[i].is_visited(epoch) && self.nodes[i].g() <= g {
                continue;
            }
            let left = goal.heuristic(seed);
            self.nodes[i].set_visit(epoch, g, DIR_SEED);
            self.open.push(g + left, i);
            nearest = nearest.min((left, i));
        }
        let mut expanded = 0;
        let mut shut = true;
        let mut reached = None;
        let mut padded = [PaddedCircle::default(); PADDED_CIRCLES];
        let padded_len = ob.extra.len().min(padded.len());
        let padded = &mut padded[..padded_len];
        for (circle, &(at, radius)) in padded.iter_mut().zip(ob.extra) {
            *circle = PaddedCircle::new(at, radius + room);
        }
        while let Some((f, at)) = self.open.pop() {
            let node = (at % NODES, at / NODES);
            let g = self.nodes[at].g();
            let left = goal.heuristic(node);
            if f > g + left {
                continue; // an entry left behind by a better way to the node
            }
            if expanded >= budget {
                shut = false;
                break;
            }
            if goal.reached(node) {
                reached = Some(at);
                shut = false;
                break;
            }
            expanded += 1;
            if left < nearest.0 {
                nearest = (left, at);
            }
            self.expand(ob, node, goal, room, padded);
        }
        if let Some(at) = reached {
            (at, false)
        } else {
            (nearest.1, shut)
        }
    }

    /// Opens every neighbour of a node a body of a room fits in, never
    /// cutting a blocked corner, when it is got to cheaper than before.
    fn expand(
        &mut self,
        ob: &Obstacles,
        node: (usize, usize),
        goal: SearchGoal,
        room: Fixed,
        padded: &[PaddedCircle],
    ) {
        let at = idx(node);
        let (g, epoch) = (self.nodes[at].g(), self.epoch);
        for (i, (dx, dy)) in NEIGHBOURS.iter().enumerate() {
            let Some(next) = offset_node(node, *dx, *dy) else {
                continue;
            };
            let diagonal = i >= 4;
            let cost = g + if diagonal { DIAGONAL } else { STRAIGHT };
            let ni = idx(next);
            if self.nodes[ni].is_visited(epoch) && self.nodes[ni].g() <= cost {
                continue;
            }
            if !self.fits_for_search(ob, next, room, padded)
                || diagonal
                    && (!self.fits_for_search(ob, (next.0, node.1), room, padded)
                        || !self.fits_for_search(ob, (node.0, next.1), room, padded))
            {
                continue;
            }
            self.nodes[ni].set_visit(epoch, cost, i as u32);
            self.open.push(cost + goal.heuristic(next), ni);
        }
    }

    /// The obstacles and room stay fixed throughout one search.
    fn fits_for_search(
        &mut self,
        ob: &Obstacles,
        node: (usize, usize),
        room: Fixed,
        padded: &[PaddedCircle],
    ) -> bool {
        let entry = &mut self.nodes[idx(node)];
        if let Some(fit) = entry.fit_cached(self.epoch) {
            return fit;
        }
        let fit = ob.fits_with_padded(node, room, padded);
        entry.set_fit(self.epoch, fit);
        fit
    }

    /// The nodes of the last search's walk where the way turns, the node it
    /// set out from first and the node it ends in last. The first is pulled
    /// out of the walk ([`pull_string`]) unless the way beyond it is not in a
    /// straight line from where the body stands.
    fn corners(&self, end: usize, spots: &mut Vec<Vec2>) {
        let coordinates = |index| (index % NODES, index / NODES);
        let center = |index| Clearance::node_center(coordinates(index));
        let step = |from, to| {
            let (fx, fy) = coordinates(from);
            let (tx, ty) = coordinates(to);
            (tx as i32 - fx as i32, ty as i32 - fy as i32)
        };
        spots.push(center(end));
        let mut child = end;
        let mut parent = parent_of(child, self.nodes[child].dir());
        while let Some(at) = parent {
            parent = parent_of(at, self.nodes[at].dir());
            if parent.is_none_or(|prev| step(prev, at) != step(at, child)) {
                spots.push(center(at));
            }
            child = at;
        }
        spots.reverse();
    }
}

/// A* with a planner used once, for routes laid outside a match's walking.
pub fn find_path(field: &Clearance, from: Vec2, to: Vec2, collision: Fixed) -> Vec<Vec2> {
    let ob = Obstacles {
        field,
        extra: &[],
        base_blockers: &[],
        team: Team::Neutral,
        fissures: &[],
        skip_fissure_of: None,
    };
    Planner::new().find_path(&ob, from, to, collision)
}

/// Costs plus estimates the open list holds apart beyond the one it is
/// taking: above the most a step raises one, a diagonal's cost plus the
/// most its estimate can fall by, twice [`DIAGONAL`].
const OPEN_SPAN: u32 = 512;

const _: () = assert!(2 * DIAGONAL < OPEN_SPAN);

/// The open list of a search, handing out its entries least cost plus
/// estimate first, then least node index: the order of a binary heap of the
/// pairs, so every search expands the same nodes in the same order.
///
/// The estimate is consistent (a step never lowers the cost plus the
/// estimate), so nothing put on the list once it is being taken from comes
/// below the cost plus estimate being taken, or [`OPEN_SPAN`] or more above
/// it. Each cost plus estimate within the span keeps its nodes unsorted in a
/// bucket of its own and only the one being taken is kept as a heap. The
/// seeds, put on before anything is taken, may lie further apart: those
/// beyond the span wait in a heap of their own until it reaches them.
#[derive(Clone)]
struct OpenList {
    /// Head index into [`Self::pool`] (or `u32::MAX` when empty) for each cost
    /// plus estimate within the span above [`Self::at`], by remainder over
    /// [`OPEN_SPAN`].
    bucket_head: [u32; OPEN_SPAN as usize],
    /// Flat intrusive node pool: `(node, next_pool_index)` so no per-bucket
    /// `Vec` ever allocates during steady-state searches.
    pool: Vec<(u32, u32)>,
    /// The nodes at the cost plus estimate being taken, least first.
    taking: BinaryHeap<Reverse<u32>>,
    /// The entries put on before anything was taken.
    seeds: Vec<(u32, u32)>,
    /// The seeds beyond the span, least first.
    beyond: BinaryHeap<Reverse<(u32, u32)>>,
    /// The cost plus estimate being taken.
    at: u32,
    /// Entries held in `bucket_head`/`pool` and `taking`.
    held: usize,
    /// Whether anything has been taken since the list was last cleared.
    taken: bool,
}

impl OpenList {
    /// An empty list.
    fn new() -> OpenList {
        OpenList {
            bucket_head: [u32::MAX; OPEN_SPAN as usize],
            pool: Vec::with_capacity(4096),
            taking: BinaryHeap::with_capacity(128),
            seeds: Vec::with_capacity(16),
            beyond: BinaryHeap::with_capacity(16),
            at: 0,
            held: 0,
            taken: false,
        }
    }

    /// Forgets every entry, keeping the room.
    fn clear(&mut self) {
        if !self.pool.is_empty() {
            self.bucket_head.fill(u32::MAX);
            self.pool.clear();
        }
        if self.held > 0 {
            self.taking.clear();
        }
        self.seeds.clear();
        self.beyond.clear();
        (self.at, self.held, self.taken) = (0, 0, false);
    }

    /// Puts a node on at a cost plus estimate.
    fn push(&mut self, f: u32, node: usize) {
        let node = u32::try_from(node).expect("a lattice index fits u32");
        if !self.taken {
            self.seeds.push((f, node));
            return;
        }
        assert!(
            f >= self.at && f - self.at < OPEN_SPAN,
            "an A* step moved the cost plus estimate out of the open list's span"
        );
        self.hold(f, node);
    }

    /// Keeps a node within the span.
    fn hold(&mut self, f: u32, node: u32) {
        if f == self.at {
            self.taking.push(Reverse(node));
        } else {
            let bucket = (f % OPEN_SPAN) as usize;
            let idx = u32::try_from(self.pool.len()).expect("open list pool index fits u32");
            self.pool.push((node, self.bucket_head[bucket]));
            self.bucket_head[bucket] = idx;
        }
        self.held += 1;
    }

    /// Takes the entry of least cost plus estimate, the least node of those.
    fn pop(&mut self) -> Option<(u32, usize)> {
        if !self.taken {
            self.taken = true;
            self.at = self.seeds.iter().map(|&(f, _)| f).min()?;
            for index in 0..self.seeds.len() {
                let (f, node) = self.seeds[index];
                if f - self.at < OPEN_SPAN {
                    self.hold(f, node);
                } else {
                    self.beyond.push(Reverse((f, node)));
                }
            }
            self.seeds.clear();
        }
        loop {
            if let Some(Reverse(node)) = self.taking.pop() {
                self.held -= 1;
                return Some((self.at, node as usize));
            }
            if self.held == 0 && self.beyond.is_empty() {
                return None;
            }
            let bucket = (self.at % OPEN_SPAN) as usize;
            let mut head = self.bucket_head[bucket];
            if head != u32::MAX {
                self.bucket_head[bucket] = u32::MAX;
                while head != u32::MAX {
                    let (node, next) = self.pool[head as usize];
                    self.taking.push(Reverse(node));
                    head = next;
                }
                continue;
            }
            self.at += 1;
            while let Some(&Reverse((f, node))) = self.beyond.peek()
                && f - self.at < OPEN_SPAN
            {
                self.beyond.pop();
                self.hold(f, node);
            }
        }
    }
}

#[derive(Clone, Copy)]
enum SearchGoal {
    Node((usize, usize)),
    Within { target: Vec2, reach: Fixed },
}

impl SearchGoal {
    #[inline]
    fn heuristic(self, node: (usize, usize)) -> u32 {
        match self {
            SearchGoal::Node(goal) => heuristic(node, goal),
            SearchGoal::Within { target, reach } => range_heuristic(node, target, reach),
        }
    }

    #[inline]
    fn reached(self, node: (usize, usize)) -> bool {
        match self {
            SearchGoal::Node(goal) => node == goal,
            SearchGoal::Within { target, reach } => {
                Clearance::node_center(node).within(target, reach)
            }
        }
    }
}

fn heuristic(a: (usize, usize), b: (usize, usize)) -> u32 {
    let dx = a.0.abs_diff(b.0) as u32;
    let dy = a.1.abs_diff(b.1) as u32;
    STRAIGHT * dx.max(dy) + (DIAGONAL - STRAIGHT) * dx.min(dy)
}

fn range_heuristic(node: (usize, usize), target: Vec2, reach: Fixed) -> u32 {
    let dist = isqrt64(Clearance::node_center(node).distance_squared(target));
    let rem = dist - i64::from(reach.raw);
    if rem <= 0 {
        return 0;
    }
    // Scale by `STRAIGHT - 1` (99) per lattice node so a cardinal step drops the estimate by
    // at most 99 (< STRAIGHT) and a diagonal step drops it by at most 141 (== DIAGONAL),
    // keeping `f = g + h` consistent for [`OpenList`].
    (rem * i64::from(STRAIGHT - 1) / i64::from(rules::units(NODE_SIZE).raw)) as u32
}

/// The closest point along the straight segment `from -> to` that stands within `reach` of `to`,
/// when that segment is clear for a body of clearance `room`.
pub fn straight_reach_stop(
    ob: &Obstacles,
    from: Vec2,
    to: Vec2,
    reach: Fixed,
    room: Fixed,
) -> Option<Vec2> {
    if reach <= Fixed::ZERO || from.within(to, reach) {
        return None;
    }
    let dist = isqrt64(from.distance_squared(to));
    // Step 1u past the reach boundary so fixed-point rounding stays strictly inside `reach`.
    let need = (dist - i64::from(reach.raw) + i64::from(Fixed::ONE.raw)).min(dist);
    if need <= 0 {
        return None;
    }
    let stop = point_along(from, to, Fixed { raw: need as i32 });
    (stop.within(to, reach) && ob.clear(from, stop, room)).then_some(stop)
}

const NEIGHBOURS: [(i32, i32); 8] = [
    (1, 0),
    (0, 1),
    (-1, 0),
    (0, -1),
    (1, 1),
    (-1, 1),
    (-1, -1),
    (1, -1),
];

/// The spot a body of a collision size may actually stand on beside a point
/// that may sit inside a building's footprint: the point itself when there
/// is room for it, else the centre of the first node with room on the way
/// out of the footprint towards `toward`.
///
/// Falls back on the nearest node with room in any direction when that way
/// out is shut too.
pub fn open_beside(ob: &Obstacles, at: Vec2, toward: Vec2, collision: Fixed) -> Vec2 {
    let room = plan_radius(collision);
    if Clearance::node_of(at).is_some_and(|node| ob.fits(node, room)) {
        return at;
    }
    node_beside(ob, at, toward, room)
        .or_else(|| Clearance::node_of(at).and_then(|node| routable_node(ob, node, room)))
        .map_or(at, Clearance::node_center)
}

/// The first node with room for a body on the way from a point towards
/// another, the point's own node included, within [`OPEN_SEARCH_NODES`].
/// None with the whole way shut, or the two points one.
fn node_beside(ob: &Obstacles, at: Vec2, toward: Vec2, room: Fixed) -> Option<(usize, usize)> {
    let dx = i64::from(toward.x.raw) - i64::from(at.x.raw);
    let dy = i64::from(toward.y.raw) - i64::from(at.y.raw);
    let len = dx.abs().max(dy.abs());
    if len == 0 {
        return None;
    }
    let sample = i64::from(rules::WALK_CELL_SIZE) << (Fixed::FRAC_BITS - 1); // half a node, raw
    let steps = i64::from(OPEN_SEARCH_NODES) * 2;
    for step in 0..=steps {
        let p = Vec2 {
            x: Fixed {
                raw: (i64::from(at.x.raw) + dx * sample * step / len) as i32,
            },
            y: Fixed {
                raw: (i64::from(at.y.raw) + dy * sample * step / len) as i32,
            },
        };
        if let Some(node) = Clearance::node_of(p)
            && ob.fits(node, room)
        {
            return Some(node);
        }
    }
    None
}

/// The node to route a body to for a goal: the goal node itself, or the
/// node with room nearest to it when there is none there.
///
/// Ties break on the inner ring, then the lower row, then the lower
/// column. None when nothing within [`OPEN_SEARCH_NODES`] has room.
fn routable_node(ob: &Obstacles, node: (usize, usize), room: Fixed) -> Option<(usize, usize)> {
    nearest_node(ob, node, room, |_| true)
}

/// Squared lattice-node distance between two nodes.
fn node_dist_sq(a: (usize, usize), b: (usize, usize)) -> i32 {
    let dx = a.0 as i32 - b.0 as i32;
    let dy = a.1 as i32 - b.1 as i32;
    dx * dx + dy * dy
}

/// The open node closest to `asked` within [`OPEN_SEARCH_NODES`], breaking equal
/// lattice-distance ties toward `toward`.
fn routable_node_toward(
    ob: &Obstacles,
    node: (usize, usize),
    toward: Vec2,
    room: Fixed,
) -> Option<(usize, usize)> {
    if ob.fits(node, room) {
        return Some(node);
    }
    let mut best: Option<(i32, i64, (usize, usize))> = None;
    for ring in 1..=OPEN_SEARCH_NODES {
        if best.is_some_and(|(had, _, _)| ring * ring > had) {
            break;
        }
        for dy in -ring..=ring {
            for dx in -ring..=ring {
                if dx.abs() != ring && dy.abs() != ring {
                    continue;
                }
                let Some(near) = offset_node(node, dx, dy).filter(|near| ob.fits(*near, room))
                else {
                    continue;
                };
                let apart = dx * dx + dy * dy;
                let to_walker = Clearance::node_center(near).distance_squared(toward);
                if best.is_none_or(|(had, had_walker, _)| {
                    apart < had || (apart == had && to_walker < had_walker)
                }) {
                    best = Some((apart, to_walker, near));
                }
            }
        }
    }
    best.map(|(_, _, found)| found)
}

/// Picks the A* goal node for `to` when walking from `from`:
/// - matches `node_beside(ob, to, from, room)` whenever it makes progress away from `start`;
/// - if `node_beside` marches all the way back to `start` (e.g. a narrow forest band between
///   `from` and a blocked marker), switches to `routable_node_toward` when an open node exists
///   strictly much closer to `asked` than `start` (at most half the distance), avoiding both
///   far-from-goal stalls and wall-edge oscillation;
/// - falls back to `routable_node`, or to `asked` itself when `to` lies deep inside a wide
///   unwalkable block far from `start` so A* still approaches the nearest reachable edge.
fn goal_node(
    ob: &Obstacles,
    asked: (usize, usize),
    to: Vec2,
    from: Vec2,
    start: (usize, usize),
    room: Fixed,
) -> Option<(usize, usize)> {
    if ob.fits(asked, room) {
        return Some(asked);
    }
    if let Some(beside) = node_beside(ob, to, from, room) {
        if beside != start {
            return Some(beside);
        }
        if let Some(nearest) = routable_node_toward(ob, asked, from, room)
            && nearest != start
            && node_dist_sq(nearest, asked) * 4 <= node_dist_sq(start, asked)
        {
            return Some(nearest);
        }
        return Some(beside);
    }
    if let Some(nearest) = routable_node(ob, asked, room) {
        return Some(nearest);
    }
    (node_dist_sq(start, asked) > OPEN_SEARCH_NODES * OPEN_SEARCH_NODES).then_some(asked)
}

/// [`routable_node`] among the nodes a test lets through.
fn nearest_node(
    ob: &Obstacles,
    node: (usize, usize),
    room: Fixed,
    lets: impl Fn((usize, usize)) -> bool,
) -> Option<(usize, usize)> {
    if ob.fits(node, room) && lets(node) {
        return Some(node);
    }
    let mut best: Option<(i32, (usize, usize))> = None;
    for ring in 1..=OPEN_SEARCH_NODES {
        if best.is_some_and(|(had, _)| ring * ring > had) {
            break;
        }
        for dy in -ring..=ring {
            for dx in -ring..=ring {
                if dx.abs() != ring && dy.abs() != ring {
                    continue;
                }
                let Some(near) =
                    offset_node(node, dx, dy).filter(|near| ob.fits(*near, room) && lets(*near))
                else {
                    continue;
                };
                let apart = dx * dx + dy * dy;
                if best.is_none_or(|(had, _)| apart < had) {
                    best = Some((apart, near));
                }
            }
        }
    }
    best.map(|(_, found)| found)
}

/// The corners a walk keeps: from where it stands and from each corner kept,
/// the walk goes straight to the farthest later corner the body can reach
/// in a line. The last corner is always kept.
fn pull_string(ob: &Obstacles, from: Vec2, corners: &mut Vec<Vec2>, room: Fixed) {
    let mut kept = 0;
    let mut anchor = from;
    let mut at = 0;
    while at < corners.len() {
        let far = (at + 1..corners.len())
            .rev()
            .find(|&later| ob.clear(anchor, corners[later], room))
            .unwrap_or(at);
        anchor = corners[far];
        corners[kept] = anchor;
        kept += 1;
        at = far + 1;
    }
    corners.truncate(kept);
}

/// Draws every corner but the last in towards the obstacle it rounds: along
/// the bisector of its two legs, as far as both legs stay clear, up to
/// [`rules::TIGHTEN_MAX`].
fn tighten(ob: &Obstacles, from: Vec2, corners: &mut [Vec2], room: Fixed) {
    let most = i64::from(rules::units(rules::TIGHTEN_MAX).raw);
    for i in 0..corners.len().saturating_sub(1) {
        let prev = if i == 0 { from } else { corners[i - 1] };
        let next = corners[i + 1];
        let corner = corners[i];
        let Some(inward) = bisector(prev, corner, next) else {
            continue;
        };
        let (mut clear, mut shut) = (0i64, most + 1);
        while shut - clear > 1 {
            let mid = (clear + shut) / 2;
            let moved = point_along(corner, corner + inward, Fixed { raw: mid as i32 });
            if ob.clear(prev, moved, room) && ob.clear(moved, next, room) {
                clear = mid;
            } else {
                shut = mid;
            }
        }
        if clear > 0 {
            corners[i] = point_along(corner, corner + inward, Fixed { raw: clear as i32 });
        }
    }
}

/// An offset from a corner along the bisector of its two legs, pointing
/// into the turn. None when the legs run straight through.
fn bisector(prev: Vec2, corner: Vec2, next: Vec2) -> Option<Vec2> {
    let unit = |to: Vec2| {
        let dx = i64::from(to.x.raw) - i64::from(corner.x.raw);
        let dy = i64::from(to.y.raw) - i64::from(corner.y.raw);
        let len = isqrt64(dx * dx + dy * dy);
        if len == 0 {
            return (0, 0);
        }
        let scale = i64::from(rules::units(4096).raw);
        (dx * scale / len, dy * scale / len)
    };
    let (ux, uy) = unit(prev);
    let (vx, vy) = unit(next);
    let (bx, by) = (ux + vx, uy + vy);
    if bx == 0 && by == 0 {
        return None;
    }
    Some(Vec2 {
        x: Fixed { raw: bx as i32 },
        y: Fixed { raw: by as i32 },
    })
}

#[cfg(test)]
mod tests {
    use std::cmp::Reverse;
    use std::collections::BinaryHeap;

    use super::{
        Clearance, DIAGONAL, Fixed, OPEN_SPAN, Obstacles, OpenList, PaddedCircle, Planner, Team,
        Vec2,
    };

    #[test]
    fn padded_circles_keep_inclusive_edges_and_wide_distances() {
        let field = Clearance::open();
        let node = (2, 2);
        let centre = Clearance::node_center(node);
        let room = Fixed::ONE;
        let radius = Fixed::from_int(2);
        let padded = radius + room;
        for (at, radius, fits) in [
            (
                Vec2 {
                    x: centre.x + padded,
                    ..centre
                },
                radius,
                false,
            ),
            (
                Vec2 {
                    x: centre.x + padded + Fixed::EPSILON,
                    ..centre
                },
                radius,
                true,
            ),
            (
                Vec2 {
                    y: centre.y + padded,
                    ..centre
                },
                radius,
                false,
            ),
            (
                Vec2 {
                    x: centre.x + padded,
                    y: centre.y + padded,
                },
                radius,
                true,
            ),
            (centre, -room, false),
            (
                Vec2 {
                    x: Fixed::MIN,
                    y: Fixed::MIN,
                },
                Fixed::MAX - room,
                true,
            ),
        ] {
            let ob = Obstacles {
                field: &field,
                extra: &[(at, radius)],
                base_blockers: &[],
                team: Team::Neutral,
                fissures: &[],
                skip_fissure_of: None,
            };
            assert_eq!(ob.fits(node, room), fits, "{at:?}, {radius:?}");
            assert_eq!(
                ob.fits_with_padded(node, room, &[PaddedCircle::new(at, radius + room)]),
                fits,
                "{at:?}, {radius:?}",
            );
        }
    }

    #[test]
    fn a_new_search_rechecks_clearance_for_its_own_room() {
        let field = Clearance::open();
        let start = (10, 10);
        let goal = (11, 10);
        let from = Clearance::node_center(start);
        let centre = Clearance::node_center(goal);
        let obstacle = Vec2 {
            y: centre.y + Fixed::from_int(8),
            ..centre
        };
        let obstacles = Obstacles {
            field: &field,
            extra: &[(obstacle, Fixed::from_int(4))],
            base_blockers: &[],
            team: Team::Neutral,
            fissures: &[],
            skip_fissure_of: None,
        };
        let mut planner = Planner::new();
        for room in [1, 4, 1] {
            let room = Fixed::from_int(room);
            let (end, _) = planner.search(
                &obstacles,
                from,
                &[start],
                super::SearchGoal::Node(goal),
                room,
                16,
            );
            assert_eq!(end == super::idx(goal), room == Fixed::ONE);
        }
    }

    /// The open list hands its entries out in the order a binary heap of the
    /// pairs would, whatever the seeds' spread, as A* puts them on: steps
    /// never below what is being taken and within twice a diagonal above it.
    #[test]
    fn the_open_list_hands_out_what_a_heap_of_the_pairs_would() {
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let mut draw = |below: u32| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % u64::from(below)) as u32
        };
        let mut open = OpenList::new();
        for _ in 0..50 {
            open.clear();
            let mut heap = BinaryHeap::new();
            for _ in 0..1 + draw(12) {
                let (f, node) = (1_000 + draw(4 * OPEN_SPAN), draw(64));
                open.push(f, node as usize);
                heap.push(Reverse((f, node)));
            }
            for _ in 0..400 {
                let Some(Reverse((f, node))) = heap.pop() else {
                    break;
                };
                assert_eq!(open.pop(), Some((f, node as usize)));
                for _ in 0..draw(4) {
                    let (step, next) = (f + draw(2 * DIAGONAL + 1), draw(64));
                    open.push(step, next as usize);
                    heap.push(Reverse((step, next)));
                }
            }
        }
    }

    #[test]
    fn range_heuristic_stays_consistent_for_open_list_steps() {
        let targets = [
            Vec2::from_ints(5000, 5000),
            Vec2::from_ints(5017, 5029),
            Vec2::from_ints(1234, 15999),
        ];
        let reaches = [
            Fixed::from_int(64),
            Fixed::from_int(300),
            Fixed::from_int(649),
            Fixed::from_int(1400),
        ];
        for target in targets {
            for reach in reaches {
                for ny in 140..175 {
                    for nx in 140..175 {
                        let node = (nx, ny);
                        let h_node = super::range_heuristic(node, target, reach);
                        if Clearance::node_center(node).within(target, reach) {
                            assert_eq!(h_node, 0);
                        }
                        for (i, &(dx, dy)) in super::NEIGHBOURS.iter().enumerate() {
                            let next = super::offset_node(node, dx, dy).unwrap();
                            let step_cost = if i >= 4 { DIAGONAL } else { super::STRAIGHT };
                            let h_next = super::range_heuristic(next, target, reach);
                            assert!(
                                step_cost + h_next >= h_node,
                                "inconsistent step {node:?}->{next:?} target={target:?} reach={reach:?}: {step_cost}+{h_next} < {h_node}"
                            );
                            assert!(
                                step_cost + h_next - h_node < OPEN_SPAN,
                                "open-list span exceeded: {step_cost}+{h_next}-{h_node} >= {OPEN_SPAN}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn range_goal_search_stops_at_cliff_edge_when_in_reach_and_routes_around_when_too_far() {
        // Horizontal cliff wall at GridNav row y = 100 (world y = 6400..6464) with a ramp gap
        // far to the east (cx = 130..=134, world x = 8320..8640).
        let mut grid = dotaoss_core::CellGrid::open();
        for cx in 70..130 {
            grid.close_cell(cx, 100);
        }
        // Place a small obstacle directly south of the hero on highground so range-goal A*
        // (not just the straight-line fast path) must navigate around it to the cliff edge.
        grid.close_cell(100, 103);
        let field = Clearance::from_cells(grid);
        let ob = Obstacles {
            field: &field,
            extra: &[],
            base_blockers: &[],
            team: Team::Neutral,
            fissures: &[],
            skip_fissure_of: None,
        };
        let collision = Fixed::from_int(27);
        let reach = Fixed::from_int(649);
        let from = Vec2::from_ints(100 * 64 + 32, 105 * 64 + 32); // (6432, 6752) on highground
        let mut planner = Planner::new();
        let mut corners = Vec::new();

        // Case 1: target 725u south on lowground (reachable from cliff edge ~256u south).
        let near_target = Vec2::from_ints(6432, 6752 - 725);
        planner.find_path_in_reach_into(
            &ob,
            (from, near_target),
            reach,
            collision,
            dotaoss_core::rules::PATH_EXPANSIONS,
            &mut corners,
        );
        let end = *corners.last().expect("path to cliff edge");
        assert!(
            end.within(near_target, reach),
            "cliff-edge endpoint {end:?} must reach {near_target:?} within {reach:?}"
        );
        assert!(
            end.y > Fixed::from_int(6464),
            "hero must stay on highground above the cliff wall (y > 6464), got {end:?}"
        );
        assert!(
            end.x < Fixed::from_int(7000),
            "hero must not detour east to the ramp (x ~ 8320), got {end:?}"
        );

        // Case 2: target 1035u south on lowground (closest cliff edge ~779u away > 649u reach).
        let far_target = Vec2::from_ints(6432, 6752 - 1035);
        planner.find_path_in_reach_into(
            &ob,
            (from, far_target),
            reach,
            collision,
            dotaoss_core::rules::PATH_EXPANSIONS,
            &mut corners,
        );
        let far_end = *corners.last().expect("path around ramp");
        assert!(
            far_end.within(far_target, reach),
            "ramp endpoint {far_end:?} must reach {far_target:?} within {reach:?}"
        );
        assert!(
            far_end.y < Fixed::from_int(6400),
            "unreachable-from-cliff target must route down the ramp onto lowground, got {far_end:?}"
        );
    }
}

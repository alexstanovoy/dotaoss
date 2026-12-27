//! Opaque harnesses driving `benches/dummy` without exposing internal ECS types.

use std::hint::black_box;

use dotaoss_core::{
    BaseBlockerDef, Catalogue, DOTA_ID, MapDef, OBSERVER_WARD, SENTRY_WARD, isqrt64, map_of,
    per_tick, rules,
};
use dotaoss_proto::{
    AbilitySlot, AttackTarget, EventKind, Fixed, HeroId, ItemId, MapId, NavTarget, Order, Pick,
    QueueMode, RulePreset, SlotId, Target, Team, TickMode, Vec2, WorldView,
};

use crate::game::systems::cadence::{beats, period_of};
use crate::game::{
    Candidates, Clearance, Command, Entity, Fnv, LocalAsk, LocalScratch, MatchConfig, Obstacles,
    World, plan_local,
};

/// Ticks between two re-issued hero orders in [`DummyBench`].
const PATROL_TICKS: u32 = 45;
/// Ticks run before every measured window in [`DummyBench`].
pub const WARMUP_TICKS: u32 = 1_800;
/// Identity of the dummy match.
const MATCH_ID: u64 = 7;
/// Seed of the dummy match.
const MASTER_KEY: [u8; 32] = [0x42; 32];
/// Ticks the dummy wards stand.
const WARD_TICKS: u32 = 12_600;
/// The map the dummy is played on.
const DUMMY_MAP: MapId = MapId(1);
/// The catalogue used to record the dummy and skirmish fingerprints.
const PINNED_CATALOGUE: Catalogue = match Catalogue::first(361) {
    Some(catalogue) => catalogue,
    None => panic!("the pinned benchmark catalogue is a prefix of this build's"),
};
/// The radius the capsule case walks a body at, in world units.
const CAPSULE_RADIUS: i32 = 8;
/// Inputs in each fixed micro case.
const MICRO_OPS: u32 = 1_000_000;
/// The spots of the dummy circuit the plan-search case routes to.
const PLAN_GOALS: [usize; 3] = [2, 4, 6];
/// Ticks between two decisions of a seat in [`SkirmishBench`].
const DECISION_TICKS: u32 = 3;
/// Identity and seed of the skirmish.
const SKIRMISH_MATCH_ID: u64 = 11;
/// Half the side of the square the heroes fight about, in world units.
const SPREAD: u32 = 500;

/// The dummy game: one world, the script it is driven by, and its last views.
pub struct DummyBench {
    world: World,
    patrol: Vec<Vec2>,
    observers: [Entity; 2],
    sentries: [Entity; 2],
    reveal: [bool; 2],
    sentries_hidden: [bool; 2],
    views: Option<(WorldView, WorldView, WorldView)>,
    project: bool,
}

impl DummyBench {
    /// Builds the dummy at tick zero.
    pub fn build_with(
        kits: &'static crate::game::systems::kit_calls::KitCalls,
        project: bool,
    ) -> Self {
        let cfg = two_fiends(MATCH_ID, MASTER_KEY, DUMMY_MAP, RulePreset::Default);
        let mut world = World::for_match(kits, &cfg, cfg.rng());
        let heroes = [
            hero_at(&world, SlotId::of::<0>()).expect("slot 0 has a hero"),
            hero_at(&world, SlotId::of::<1>()).expect("slot 1 has a hero"),
        ];
        let stage = stage(world.map);
        place(&mut world, heroes[0], stage.patrol[0]);
        place(&mut world, heroes[1], stage.patrol[stage.patrol.len() / 2]);
        let observers = [
            world.spawn_ward(
                &OBSERVER_WARD,
                (Team::Radiant, stage.west),
                WARD_TICKS,
                (None, None),
            ),
            world.spawn_ward(
                &OBSERVER_WARD,
                (Team::Dire, stage.east),
                WARD_TICKS,
                (None, None),
            ),
        ];
        let sentries = [
            world.spawn_ward(
                &SENTRY_WARD,
                (Team::Dire, stage.west + Vec2::from_ints(300, 0)),
                WARD_TICKS,
                (None, None),
            ),
            world.spawn_ward(
                &SENTRY_WARD,
                (Team::Radiant, stage.east + Vec2::from_ints(300, 0)),
                WARD_TICKS,
                (None, None),
            ),
        ];
        world.settle();
        let mut dummy = Self {
            world,
            patrol: stage.patrol,
            observers,
            sentries,
            reveal: [false; 2],
            sentries_hidden: [false; 2],
            views: None,
            project,
        };
        (dummy.reveal, dummy.sentries_hidden) = dummy.check_reveal();
        dummy
    }

    fn check_reveal(&self) -> ([bool; 2], [bool; 2]) {
        (
            [
                self.world.can_see(Team::Radiant, self.observers[1]),
                self.world.can_see(Team::Dire, self.observers[0]),
            ],
            [
                !self.world.can_see(Team::Radiant, self.sentries[0]),
                !self.world.can_see(Team::Dire, self.sentries[1]),
            ],
        )
    }

    /// One tick: the orders due now, then the world's own step, then the
    /// views a server tick projects.
    pub fn step(&mut self) {
        let now = self.world.tick;
        let mut cmds = Vec::new();
        if beats(now, period_of(PATROL_TICKS)) {
            let at = (now / PATROL_TICKS) as usize;
            for (index, slot) in [SlotId::of::<0>(), SlotId::of::<1>()]
                .into_iter()
                .enumerate()
            {
                let point = self.patrol[(at + index * self.patrol.len() / 2) % self.patrol.len()];
                cmds.push(
                    Command::unit(
                        slot,
                        None,
                        Order::Move {
                            target: NavTarget::Pos(point),
                        },
                        QueueMode::Now,
                        0,
                    )
                    .into(),
                );
            }
        }
        self.world.advance_trusted(&cmds);
        if self.project {
            self.views = Some((
                self.world.view_full(),
                self.world.view(Team::Radiant),
                self.world.view(Team::Dire),
            ));
        }
    }

    pub fn tick(&self) -> u32 {
        self.world.tick
    }

    pub fn reveal(&self) -> [bool; 2] {
        self.reveal
    }

    pub fn sentries_hidden(&self) -> [bool; 2] {
        self.sentries_hidden
    }

    /// The world fingerprint and the view fingerprint of the last tick.
    pub fn digest(&self) -> (u64, u64) {
        let views = self.views.as_ref().map_or(0, view_digest);
        (self.world.hash(), views)
    }
}

/// A Map2 match between two Shadow Fiends and the stream that drives them.
pub struct SkirmishBench {
    world: World,
    fronts: [Vec2; 2],
    state: u64,
    digest: Fnv,
}

impl SkirmishBench {
    /// The skirmish at tick zero.
    pub fn build_with(kits: &'static crate::game::systems::kit_calls::KitCalls) -> Self {
        let cfg = two_fiends(SKIRMISH_MATCH_ID, [0x11; 32], DOTA_ID, RulePreset::SoloMid);
        let world = World::for_match(kits, &cfg, cfg.rng());
        let tower = |towers: &[(u8, u8, Vec2)]| {
            towers
                .iter()
                .find(|&&(lane, tier, _)| lane == rules::LANE_MID && tier == 1)
                .map(|&(_, _, at)| at)
                .expect("a first mid tower")
        };
        let (west, east) = (
            tower(world.map.radiant_towers),
            tower(world.map.dire_towers),
        );
        let third = |from: Vec2, to: Vec2| {
            Vec2::from_ints(
                from.x.to_int() + (to.x.to_int() - from.x.to_int()) / 6,
                from.y.to_int() + (to.y.to_int() - from.y.to_int()) / 6,
            )
        };
        Self {
            world,
            fronts: [third(west, east), third(east, west)],
            state: 0x5eed_0000_0000_0001,
            digest: Fnv::new(),
        }
    }

    /// One tick: the orders due, validated, the world advanced, and
    /// both sides' views and events taken.
    pub fn step(&mut self) {
        let mut commands = Vec::new();
        if beats(self.world.tick, period_of(DECISION_TICKS)) {
            for (slot, front) in [SlotId::of::<0>(), SlotId::of::<1>()]
                .into_iter()
                .zip(self.fronts)
            {
                let order = self.order(front);
                if self.world.validate_order(slot, None, &order).is_ok() {
                    commands.push(Command::unit(slot, None, order, QueueMode::Now, 0).into());
                }
            }
        }
        let events = self.world.advance_trusted(&commands);
        for team in [Team::Radiant, Team::Dire] {
            let view = self.world.view(team);
            let told: Vec<EventKind> = events
                .iter()
                .filter(|event| event.visible_to().tells(team))
                .map(|event| event.kind())
                .collect();
            fold(&mut self.digest, &view, told.len());
        }
    }

    pub fn tick(&self) -> u32 {
        self.world.tick
    }

    pub fn has_victor(&self) -> bool {
        self.world.victor().is_some()
    }

    /// The world fingerprint and the fingerprint of everything handed out.
    pub fn digest(&self) -> (u64, u64) {
        (self.world.hash(), self.digest.done())
    }

    fn order(&mut self, front: Vec2) -> Order {
        match self.draw() % 12 {
            0 => Order::Cast {
                slot: AbilitySlot::new((self.draw() % 3) as u8).expect("slot 0..3 fits"),
                target: Target::None,
            },
            1 => Order::Learn {
                slot: AbilitySlot::new((self.draw() % 4) as u8).expect("slot 0..4 fits"),
            },
            2 => Order::Buy {
                item: ItemId::MANGO,
            },
            _ => {
                let span = u64::from(SPREAD) * 2 + 1;
                let dx = (self.draw() % span) as i32 - SPREAD as i32;
                let dy = (self.draw() % span) as i32 - SPREAD as i32;
                Order::Attack {
                    target: AttackTarget::Pos(Vec2::from_ints(
                        front.x.to_int() + dx,
                        front.y.to_int() + dy,
                    )),
                }
            }
        }
    }

    fn draw(&mut self) -> u64 {
        self.state ^= self.state << 13;
        self.state ^= self.state >> 7;
        self.state ^= self.state << 17;
        self.state
    }
}

/// Fixed inputs for the `capsule_clear` micro benchmark.
pub struct CapsuleBench {
    field: Clearance,
    radius: Fixed,
    pairs: Vec<(Vec2, Vec2)>,
}

impl Default for CapsuleBench {
    fn default() -> Self {
        Self::new()
    }
}

impl CapsuleBench {
    pub fn new() -> Self {
        Self {
            field: Clearance::of_map(map_of(DUMMY_MAP)),
            radius: Fixed::from_int(CAPSULE_RADIUS),
            pairs: capsule_pairs(),
        }
    }

    pub fn len(&self) -> u64 {
        self.pairs.len() as u64
    }

    pub fn is_empty(&self) -> bool {
        self.pairs.is_empty()
    }

    pub fn digest(&self) -> u64 {
        let answers: Vec<u64> = self
            .pairs
            .iter()
            .map(|&(from, to)| u64::from(self.field.capsule_clear(from, to, self.radius)))
            .collect();
        fingerprint(&answers)
    }

    pub fn run_once(&self) -> bool {
        let mut sink = false;
        for &(from, to) in &self.pairs {
            sink ^= black_box(self.field.capsule_clear(
                black_box(from),
                black_box(to),
                self.radius,
            ));
        }
        black_box(sink)
    }
}

/// Fixed inputs for the `plan_local` micro benchmark.
pub struct PlanBench {
    field: Clearance,
    bodies: [(Vec2, Fixed); 2],
    base_blockers: &'static [BaseBlockerDef],
    team: Team,
    asks: Vec<LocalAsk>,
    scratch: LocalScratch,
}

impl PlanBench {
    pub fn new_with(kits: &'static crate::game::systems::kit_calls::KitCalls) -> Self {
        let dummy = DummyBench::build_with(kits, false);
        let hero = hero_at(&dummy.world, SlotId::of::<0>()).expect("slot 0 has a hero");
        let transform = *dummy
            .world
            .transform
            .get(hero)
            .expect("the hero stands somewhere");
        let stats = *dummy.world.stats.get(hero).expect("the hero is settled");
        let hull = *dummy.world.hull.get(hero).expect("the hero has a body");
        let bodies = [
            (
                transform.pos + Vec2::from_ints(180, 120),
                Fixed::from_int(24),
            ),
            (
                transform.pos + Vec2::from_ints(-140, 90),
                Fixed::from_int(24),
            ),
        ];
        let asks: Vec<LocalAsk> = PLAN_GOALS
            .iter()
            .map(|&goal| LocalAsk {
                from: transform.pos,
                facing: transform.facing,
                goal: dummy.patrol[goal],
                arrive: rules::units(rules::WAYPOINT_RADIUS),
                radius: hull.collision,
                step: per_tick(stats.move_speed),
                turn_rate: stats.turn_rate,
            })
            .collect();
        Self {
            field: Clearance::of_map(map_of(DUMMY_MAP)),
            bodies,
            base_blockers: dummy.world.active_base_blockers(),
            team: dummy
                .world
                .team
                .get(hero)
                .copied()
                .expect("the hero has a side"),
            asks,
            scratch: LocalScratch::new(),
        }
    }

    pub fn len(&self) -> u64 {
        self.asks.len() as u64
    }

    pub fn is_empty(&self) -> bool {
        self.asks.is_empty()
    }

    pub fn digest(&mut self) -> u64 {
        let ob = Obstacles {
            field: &self.field,
            extra: &self.bodies,
            base_blockers: self.base_blockers,
            team: self.team,
            fissures: &[],
            skip_fissure_of: None,
        };
        let mut hash = Fnv::new();
        for ask in &self.asks {
            let (steps, reached) = plan_local(&ob, ask, &mut self.scratch);
            hash.some(reached);
            hash.u32(steps.len() as u32);
            for &step in &steps {
                hash.vec2(step);
            }
        }
        hash.done()
    }

    pub fn run_once(&mut self) -> u64 {
        let ob = Obstacles {
            field: &self.field,
            extra: &self.bodies,
            base_blockers: self.base_blockers,
            team: self.team,
            fissures: &[],
            skip_fissure_of: None,
        };
        let mut sink = 0u64;
        for ask in &self.asks {
            sink ^= black_box(plan_local(&ob, ask, &mut self.scratch)).0.len() as u64;
        }
        black_box(sink)
    }
}

/// Fixed inputs for the `reachable_hostile` and `best_valid_in_range` micro benchmarks.
pub struct TargetingBench {
    dummy: DummyBench,
    asks: Vec<(Entity, Fixed)>,
    bodies: Vec<Entity>,
    candidates: Candidates,
}

impl TargetingBench {
    pub fn new_with(kits: &'static crate::game::systems::kit_calls::KitCalls) -> Self {
        let mut dummy = DummyBench::build_with(kits, false);
        for _ in 0..WARMUP_TICKS {
            dummy.step();
        }
        let world = &dummy.world;
        let asks: Vec<(Entity, Fixed)> = [SlotId::of::<0>(), SlotId::of::<1>()]
            .into_iter()
            .filter_map(|slot| hero_at(world, slot))
            .map(|hero| {
                let reach = world
                    .stats
                    .get(hero)
                    .expect("the hero is settled")
                    .acquisition;
                (hero, reach)
            })
            .collect();
        let bodies: Vec<Entity> = world.entities.iter().collect();
        let candidates = world.candidates();
        Self {
            dummy,
            asks,
            bodies,
            candidates,
        }
    }

    pub fn pairs_len(&self) -> u64 {
        (self.asks.len() * self.bodies.len()) as u64
    }

    pub fn asks_len(&self) -> u64 {
        self.asks.len() as u64
    }

    pub fn digest(&self) -> u64 {
        let world = &self.dummy.world;
        let mut hash = Fnv::new();
        for &(seeker, reach) in &self.asks {
            match world.best_valid_in_range(seeker, reach, &world.candidates()) {
                Some(target) => {
                    hash.some(true);
                    hash.entity(target);
                }
                None => hash.some(false),
            }
        }
        for &(seeker, reach) in &self.asks {
            for &other in &self.bodies {
                hash.some(world.hostile(seeker, other));
                hash.some(world.reachable(seeker, reach, other));
            }
        }
        hash.done()
    }

    pub fn run_reachable_hostile(&self) -> u32 {
        let world = &self.dummy.world;
        let mut sink = 0u32;
        for &(seeker, reach) in &self.asks {
            for &other in &self.bodies {
                sink += u32::from(black_box(world.hostile(seeker, other)));
                sink += u32::from(black_box(world.reachable(seeker, reach, other)));
            }
        }
        black_box(sink)
    }

    pub fn run_best_valid(&self) -> u32 {
        let world = &self.dummy.world;
        let mut sink = 0u32;
        for &(seeker, reach) in &self.asks {
            sink += u32::from(
                black_box(world.best_valid_in_range(seeker, reach, &self.candidates)).is_some(),
            );
        }
        black_box(sink)
    }
}

/// The fixed positives the isqrt64 case takes its roots of.
pub fn isqrt_inputs() -> Vec<i64> {
    draws(MICRO_OPS)
        .into_iter()
        .map(|n| (n >> 1) as i64)
        .collect()
}

/// The roots of the inputs, for the case's digest.
pub fn isqrt_answers(inputs: &[i64]) -> Vec<u64> {
    inputs.iter().map(|&n| isqrt64(n) as u64).collect()
}

/// The fingerprint of a list of numbers.
pub fn fingerprint(numbers: &[u64]) -> u64 {
    let mut hash = Fnv::new();
    for &number in numbers {
        hash.u64(number);
    }
    hash.done()
}

struct Stage {
    patrol: Vec<Vec2>,
    west: Vec2,
    east: Vec2,
}

fn stage(map: &'static MapDef) -> Stage {
    let from = map.creep_spawns[0][0];
    let to = map.creep_spawns[1][0];
    let mid = lerp(from, to, 1, 2);
    let side = Vec2::from_ints(-360, 480);
    let west = mid - side;
    let east = mid + side;
    let patrol = vec![
        from,
        lerp(from, to, 1, 3),
        map.camps[0].pos,
        west,
        mid,
        east,
        map.camps[1].pos,
        lerp(from, to, 2, 3),
        to,
    ];
    Stage { patrol, west, east }
}

fn lerp(from: Vec2, to: Vec2, num: i32, den: i32) -> Vec2 {
    let (x0, y0) = (from.x.to_int(), from.y.to_int());
    let (x1, y1) = (to.x.to_int(), to.y.to_int());
    Vec2::from_ints(x0 + (x1 - x0) * num / den, y0 + (y1 - y0) * num / den)
}

fn two_fiends(match_id: u64, master_key: [u8; 32], map: MapId, preset: RulePreset) -> MatchConfig {
    let pick = |slot, team| Pick {
        slot,
        team,
        hero: HeroId::SHADOW_FIEND,
    };
    MatchConfig {
        starting_gold_lost: Vec::new(),
        economy_events: Vec::new(),
        match_id,
        stream: match_id,
        master_key,
        picks: vec![
            pick(SlotId::of::<0>(), Team::Radiant),
            pick(SlotId::of::<1>(), Team::Dire),
        ],
        map,
        rules: dotaoss_core::rules_for(map, preset),
        mode: TickMode::Lockstep,
        ack_timeout_ticks: 0,
        cheats: false,
        spawn_modifiers: Vec::new(),
        immortal_structures: false,
        immortal_heroes: false,
        neutral_items: false,
        death_limit_override: None,
        fixed_respawn_override: None,
        skip_fountain_linger: false,
        catalogue: PINNED_CATALOGUE,
    }
}

fn hero_at(world: &World, slot: SlotId) -> Option<Entity> {
    world.seat(slot).and_then(|seat| seat.unit)
}

fn place(world: &mut World, hero: Entity, at: Vec2) {
    if let Some(transform) = world.transform.get_mut(hero) {
        transform.pos = at;
    }
}

fn view_digest(views: &(WorldView, WorldView, WorldView)) -> u64 {
    let mut hash = Fnv::new();
    for view in [&views.0, &views.1, &views.2] {
        hash.u32(view.tick.index());
        match view.viewer {
            Some(team) => {
                hash.some(true);
                hash.team(team);
            }
            None => hash.some(false),
        }
        hash.u32(view.units.len() as u32);
        for unit in &view.units {
            hash.u32(unit.id.index());
            hash.u32(unit.id.generation());
            hash.vec2(unit.pos);
            hash.i32(unit.hp);
        }
        hash.u32(view.projectiles.len() as u32);
        hash.u32(view.loot.len() as u32);
    }
    hash.done()
}

fn fold(hash: &mut Fnv, view: &WorldView, events: usize) {
    hash.u32(view.tick.index());
    hash.u32(events as u32);
    hash.u32(view.units.len() as u32);
    for unit in &view.units {
        hash.u32(unit.id.index());
        hash.u32(unit.id.generation());
        hash.vec2(unit.pos);
        hash.i32(unit.hp);
        hash.i32(unit.mana);
        hash.u32(unit.effects.len() as u32);
    }
    hash.u32(view.projectiles.len() as u32);
    hash.u32(view.loot.len() as u32);
}

fn capsule_pairs() -> Vec<(Vec2, Vec2)> {
    let map = map_of(DUMMY_MAP);
    let (start, end) = (map.creep_spawns[0][0], map.creep_spawns[1][0]);
    let side = Vec2::from_ints(-568, 768);
    let steps = [
        Vec2::from_ints(48, 0),
        Vec2::from_ints(-48, 0),
        Vec2::from_ints(0, 48),
        Vec2::from_ints(0, -48),
    ];
    let mut numbers = draws(MICRO_OPS.saturating_mul(4)).into_iter();
    let mut out = Vec::with_capacity(MICRO_OPS as usize);
    for _ in 0..MICRO_OPS {
        let along = (numbers.next().expect("four numbers a pair") % 1001) as i32;
        let jitter = (numbers.next().expect("four numbers a pair") % 1001) as i32 - 500;
        let step = steps[(numbers.next().expect("four numbers a pair") % 4) as usize];
        let anchor = Vec2::from_ints(
            start.x.to_int()
                + (end.x.to_int() - start.x.to_int()) * along / 1000
                + side.x.to_int() * jitter / 1000,
            start.y.to_int()
                + (end.y.to_int() - start.y.to_int()) * along / 1000
                + side.y.to_int() * jitter / 1000,
        );
        out.push((anchor, anchor + step));
    }
    out
}

fn draws(count: u32) -> Vec<u64> {
    let mut state = 0x1234_5678_9abc_def0u64;
    let mut out = Vec::with_capacity(count as usize);
    for _ in 0..count {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        out.push(state);
    }
    out
}

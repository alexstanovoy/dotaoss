//! A snapshot captured into the memory of a retired one is the snapshot a fresh capture gives, and
//! takes no memory of its own.

use dotaoss_world::LocalMatchKits as _;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::BTreeMap;

use dotaoss_bot_sdk::{BotSession, memory::Snapshot, test_support::open_sessions};
use dotaoss_client_sdk::IssuedOrder;
use dotaoss_core::{Catalogue, DOTA_ID, rules_for};
use dotaoss_proto::{
    AbilitySlot, AttackTarget, Audience, Body, Cheat, CheatGold, HeroId, ItemId, ItemSlot, Line,
    Order, OutgoingOrder, Pick, Ping, PingAt, PingKind, PutTarget, RulePreset, RuneKind, SlotId,
    Target, Team, TickMode, Vec2,
};
use dotaoss_world::{MatchConfig, OrderDelay, local::LocalMatch};

thread_local! {
    /// How often this thread has allocated: the threads of the test harness do so, too.
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

struct CountingAlloc;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

// SAFETY: delegates directly to `System` and only increments a counter of the thread.
unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.set(ALLOCATIONS.get() + 1);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOCATIONS.set(ALLOCATIONS.get() + 1);
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

const HEROES: [(Team, HeroId); 4] = [
    (Team::Radiant, HeroId::FURION),
    (Team::Radiant, HeroId::SNIPER),
    (Team::Dire, HeroId::MIRANA),
    (Team::Dire, HeroId::LINA),
];

/// Long enough for waves to meet and fall, for heroes to die and rise, and for units to come and go in the fog.
const TICKS: u32 = 1_800;

fn opened() -> (LocalMatch, Vec<BotSession>) {
    let config = MatchConfig {
        match_id: 7,
        master_key: [7; 32],
        stream: 1,
        picks: HEROES
            .iter()
            .zip(0..)
            .map(|(&(team, hero), slot)| Pick {
                slot: SlotId::new(slot).expect("a slot"),
                team,
                hero,
            })
            .collect(),
        map: DOTA_ID,
        rules: rules_for(DOTA_ID, RulePreset::Default),
        mode: TickMode::Lockstep,
        ack_timeout_ticks: 150,
        cheats: true,
        spawn_modifiers: Vec::new(),
        immortal_structures: false,
        immortal_heroes: false,
        neutral_items: false,
        death_limit_override: None,
        fixed_respawn_override: None,
        skip_fountain_linger: false,
        starting_gold_lost: Vec::new(),
        catalogue: Catalogue::FULL,
        economy_events: Vec::new(),
    };
    let (game, opening) = LocalMatch::new(&config, &[OrderDelay::NONE]).expect("a match");
    let (sessions, _) = open_sessions(&HEROES, opening);
    (game, sessions)
}

const MIDDLE: Vec2 = Vec2::from_ints(9_216, 9_216);

/// How often the heroes meet again.
const ROUND: u32 = 150;

/// What a seat orders on a tick. An outfit and a place in the middle at first; then, round by round, a spell at the
/// middle and a walk through the enemy, so that heroes fight, fall and come back. Beside that a seat of each side
/// eats a tree, drops an item, buys from afar and reads a scroll.
fn orders(tick: u32, seat: usize, session: &BotSession) -> Vec<IssuedOrder> {
    let hero = |order| vec![IssuedOrder::hero(order)];
    let first_of_its_side = seat.is_multiple_of(2);
    match (tick, tick % ROUND) {
        (0, _) => outfit(),
        (1, _) => (0..3).map(learn).collect(),
        (5, _) if first_of_its_side => hero(Order::Put {
            slot: ItemSlot::of::<1>(),
            target: PutTarget::Pos(MIDDLE),
        }),
        (30, _) if first_of_its_side => {
            let tree = tree_by_the_middle(session, seat);
            vec![
                IssuedOrder::cheat(Cheat::Teleport { at: tree }),
                IssuedOrder::hero(Order::Use {
                    slot: ItemSlot::of::<0>(),
                    target: Target::Pos(tree),
                }),
            ]
        }
        (_, 40) => hero(Order::Buy {
            item: ItemId::IRON_BRANCH,
        }),
        (_, 120) if !first_of_its_side => hero(Order::Use {
            slot: ItemSlot::TOWN_PORTAL,
            target: Target::None,
        }),
        (_, 0) => vec![IssuedOrder::cheat(Cheat::Teleport { at: MIDDLE })],
        (150.., 1) => hero(Order::Cast {
            slot: ability([0, 0, 1, 0][seat]),
            target: Target::Pos(MIDDLE),
        }),
        (_, 60) => {
            let far = if seat < 2 { 2_000 } else { -2_000 };
            hero(Order::Attack {
                target: AttackTarget::Pos(MIDDLE + Vec2::from_ints(far, far)),
            })
        }
        _ => Vec::new(),
    }
}

fn outfit() -> Vec<IssuedOrder> {
    let item = |item| IssuedOrder::cheat(Cheat::Item { item });
    vec![
        IssuedOrder::cheat(Cheat::StartGame),
        IssuedOrder::cheat(Cheat::Wtf { on: true }),
        IssuedOrder::cheat(Cheat::Levels { count: 5 }),
        IssuedOrder::cheat(Cheat::Gold {
            amount: CheatGold::of::<5_000>(),
        }),
        item(ItemId::TANGO),
        item(ItemId::IRON_BRANCH),
        item(ItemId::TOWN_PORTAL_SCROLL),
        IssuedOrder::cheat(Cheat::Teleport { at: MIDDLE }),
        IssuedOrder::cheat(Cheat::SpawnRune {
            kind: RuneKind::Haste,
            at: MIDDLE + Vec2::from_ints(400, -400),
        }),
    ]
}

fn ability(slot: u8) -> AbilitySlot {
    AbilitySlot::new(slot).expect("a slot of the bar")
}

fn learn(slot: u8) -> IssuedOrder {
    IssuedOrder::hero(Order::Learn {
        slot: ability(slot),
    })
}

/// What a seat says on a tick: a ping a round.
fn lines(tick: u32) -> Vec<Line> {
    let ping = Line {
        to: Audience::Team,
        body: Body::Ping(Ping {
            kind: PingKind::Regular,
            at: PingAt::Spot(MIDDLE),
        }),
    };
    (tick % ROUND == 20).then_some(ping).into_iter().collect()
}

/// The `nth` tree of the map, counted from the middle.
fn tree_by_the_middle(session: &BotSession, nth: usize) -> Vec2 {
    let mut trees = session.statics().trees().to_vec();
    trees.sort_by_key(|tree| tree.distance_squared(MIDDLE));
    trees[nth]
}

fn step(game: &mut LocalMatch, sessions: &mut [BotSession], tick: u32) {
    let sent: Vec<Vec<OutgoingOrder>> = sessions
        .iter_mut()
        .enumerate()
        .map(|(seat, session)| {
            let mut sent = Vec::new();
            for order in orders(tick, seat, session) {
                let seen = session.tick().expect("a view");
                let mut ready = session.seated().expect("a seat");
                ready
                    .issue_unchecked(order, seen, |order| {
                        sent.push(order.clone());
                        Ok::<(), ()>(())
                    })
                    .expect("an order");
            }
            sent
        })
        .collect();
    let sent: Vec<&[OutgoingOrder]> = sent.iter().map(Vec::as_slice).collect();
    let lines = lines(tick);
    let told = game
        .step_with_lines(&sent, &[lines.as_slice(); HEROES.len()])
        .expect("a tick");
    for (session, stream) in sessions.iter_mut().zip(told.streams) {
        for message in stream {
            session.ingest(message, &mut ()).expect("a message");
        }
    }
}

/// Compares every field, and notes which of the lists held an entry: a field left out is a compile error here.
macro_rules! assert_same {
    ($reused:expr, $fresh:expr, $filled:expr; lists: $($list:ident)*; others: $($field:ident)*) => {
        let Snapshot { map, $($list,)* $($field),* } = $reused;
        assert!(std::ptr::eq(*map, $fresh.map));
        $(assert_eq!($field, &$fresh.$field, "{} on tick {}", stringify!($field), $fresh.tick);)*
        $(
            assert_eq!($list, &$fresh.$list, "{} on tick {}", stringify!($list), $fresh.tick);
            *$filled.entry(stringify!($list)).or_default() |= !$list.is_empty();
        )*
    };
}

fn assert_equal(reused: &Snapshot, fresh: &Snapshot, filled: &mut BTreeMap<&'static str, bool>) {
    assert_same!(reused, fresh, filled;
        lists: felled_trees planted_trees players units talents stock attacks workshop_events workshop_castability
            action_impacts projectiles linear_velocities teleports pings runes loot lairs ground_zones;
        others: ended statics team tick game_tick day_tick time_of_day_override horn catalogue glyph_cooldown
            item_refusals lane_fronts
    );
}

#[test]
fn a_snapshot_in_the_memory_of_a_retired_one_equals_a_fresh_one_on_every_tick_of_a_fight() {
    let (mut game, mut sessions) = opened();
    let mut spare = [None, None];
    let mut filled = BTreeMap::new();
    let (mut hidden, mut fallen, mut shrunk) = (false, false, false);
    let (mut used, mut stored) = (false, false);
    for tick in 0..TICKS {
        step(&mut game, &mut sessions, tick);
        for (spare, session) in spare.iter_mut().zip([&sessions[0], &sessions[2]]) {
            let retired: Option<Snapshot> = spare.take();
            let units = retired.as_ref().map_or(0, |held| held.units.len());
            let stashes = retired.as_ref().map(stashes);
            let fresh = Snapshot::capture(session).expect("a fresh snapshot");
            let reused = Snapshot::capture_reusing(session, retired).expect("a reused snapshot");
            assert_equal(&reused, &fresh, &mut filled);
            hidden |= fresh.units.iter().any(|known| !known.visible);
            fallen |= fresh.players.iter().any(|player| player.kit.is_some());
            shrunk |= fresh.units.len() < units;
            used |= fresh
                .units
                .iter()
                .any(|known| known.last_item_use.is_some());
            stored |= stashes.is_some_and(|before| before != self::stashes(&fresh));
            *spare = Some(reused);
        }
    }
    filled.retain(|_, held| !*held);
    assert!(
        filled.is_empty(),
        "empty all the fight: {:?}",
        filled.keys()
    );
    assert!(hidden, "a unit went out of sight");
    assert!(fallen, "a hero of the side fell");
    assert!(shrunk, "the side forgot units");
    assert!(used, "a unit of the side used an item");
    assert!(stored, "a stash of the side changed");
}

/// How many items each stash the side is told of holds.
fn stashes(snapshot: &Snapshot) -> Vec<usize> {
    let held = |player: &dotaoss_bot_sdk::memory::Player| {
        player
            .stash
            .as_ref()
            .map(|stash| stash.iter().flatten().count())
    };
    snapshot.players.iter().filter_map(held).collect()
}

#[test]
fn a_turn_captured_again_over_its_own_snapshot_takes_no_memory() {
    let (mut game, mut sessions) = opened();
    for tick in 0..TICKS {
        step(&mut game, &mut sessions, tick);
        for session in [&sessions[0], &sessions[2]] {
            let retired = Snapshot::capture(session).expect("a snapshot");
            let before = ALLOCATIONS.get();
            let again = Snapshot::capture_reusing(session, Some(retired)).expect("a snapshot");
            assert_eq!(ALLOCATIONS.get() - before, 0, "tick {tick}");
            drop(again);
        }
    }
}

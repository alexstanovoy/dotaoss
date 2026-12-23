//! What the Lua host costs a match of bots: questions about location visibility, handle lookups, and a window of a
//! five-against-five match, measured with criterion.
//!
//! ```text
//! cargo bench -p dotaoss_lua --bench lua_host
//! ```
//!
//! The scripts are the ones in this file. What they see and order is pinned below and checked before anything is
//! measured, so a host that got faster gives the same answers.

#![forbid(unsafe_code)]

#[path = "../../tests/support/mod.rs"]
mod support;

use std::hint::black_box;

use criterion::{BatchSize, Criterion, Throughput, criterion_group, criterion_main};
use dotaoss_bot_sdk::BotSession;
use dotaoss_core::{DOTA_ID, rules};
use dotaoss_lua::{BotSeat, LuaTeam, ModuleBank, SCRIPT_LIMITS};
use dotaoss_proto::{
    Cheat, HeroId, ItemId, NavTarget, Order, SlotId, Team, Vec2, encode_frame_to_vec,
};
use dotaoss_world::local::LocalMatch;

const HEROES: [(Team, HeroId); 10] = [
    (Team::Radiant, HeroId::SVEN),
    (Team::Radiant, HeroId::LINA),
    (Team::Radiant, HeroId::CRYSTAL_MAIDEN),
    (Team::Radiant, HeroId::AXE),
    (Team::Radiant, HeroId::ZEUS),
    (Team::Dire, HeroId::PUDGE),
    (Team::Dire, HeroId::SHADOW_FIEND),
    (Team::Dire, HeroId::JUGGERNAUT),
    (Team::Dire, HeroId::LION),
    (Team::Dire, HeroId::SNIPER),
];

/// The seats of a team.
const SEATS: usize = HEROES.len() / 2;

/// The lane each seat of a team stands in: two on top, one in the middle, two at the bottom.
const LANES: [u8; SEATS] = [
    rules::LANE_TOP,
    rules::LANE_TOP,
    rules::LANE_MID,
    rules::LANE_BOT,
    rules::LANE_BOT,
];

/// How long the match runs before a window opens: the first waves have met in every lane.
const OPENING_TICKS: u32 = 1_200;

/// Ticks of the match window.
const MATCH_TICKS: u32 = 600;

/// The turns one team's scripts are asked for, over what its seats saw in the match window.
const TURNS: usize = 120;

/// The cells a team of ordinary scripts asks about in a tick.
const SPARSE_CELLS: usize = 16;

/// Sweeps of the map: a medium scan that stays below the per-tick threshold, one question past the threshold (paying
/// for both modes), and every cell on the map.
const SWEPT_CELLS: [usize; 3] = [129, 1_025, rules::GRID_CELLS * rules::GRID_CELLS];

/// The turns of a sweep: one over the whole map is mostly the interpreter's own work.
const SWEEP_TURNS: usize = 30;

/// What the scripts reported over all turns of each workload.
const SPARSE_DIGEST: u64 = 0x7a85_e1b3_225d_65d8;
const SWEEP_DIGESTS: [u64; SWEPT_CELLS.len()] = [
    0xe0a1_e7c2_895c_edbd,
    0x4e8e_78c8_ced6_d51d,
    0x05ad_ab53_83a8_ed72,
];
const HANDLES_DIGEST: u64 = 0x280f_7619_b3fd_ec55;

/// The world at the end of the match window, and all orders sent in it.
const MATCH_DIGEST: (u64, u64) = (0xa907_8b39_b92c_4591, 0xdc17_117f_a60f_2814);

/// Each bot asks about places round its hero, and the team about [`SPARSE_CELLS`] in all.
const SPARSE: &str = r#"
local offsets = {
    {400, 0}, {0, 400}, {-400, 0}, {0, -400}, {600, 600}, {-600, 600}, {-600, -600}, {600, -600},
    {1100, 0}, {0, 1100}, {-1100, 0}, {0, -1100}, {1400, 1400}, {-1400, 1400}, {-1400, -1400}, {1400, -1400},
}
local sum = 0
function Think()
    local bot = GetBot()
    local at = bot:GetLocation()
    for place = 1 + bot:GetPlayerID() % 5, CELLS, 5 do
        local offset = offsets[place]
        if IsLocationVisible(Vector(at.x + offset[1], at.y + offset[2], 0)) then
            sum = (sum * 2 + place) % 8191
        end
    end
    bot:Action_MoveToLocation(Vector(sum, CELLS, 0))
end
"#;

/// The bots share out CELLS cells, scattered over the map.
const SWEEP: &str = r#"
local sum = 0
function Think()
    local bot = GetBot()
    for question = bot:GetPlayerID() % 5, CELLS - 1, 5 do
        local cell = question * 7919 % (288 * 288)
        local x = cell % 288
        local y = (cell - x) / 288
        if IsLocationVisible(Vector(x * 64 - 9184, y * 64 - 9184, 0)) then
            sum = (sum * 2 + question) % 8191
        end
    end
    bot:Action_MoveToLocation(Vector(sum, CELLS % 8191, 0))
end
"#;

/// Each bot reads every unit, its abilities and its items over and over, as the modes of a script do one after another.
const HANDLES: &str = r#"
local sum = 0
function Think()
    local bot = GetBot()
    for mode = 1, 4 do
        for _, unit in ipairs(GetUnitList(UNIT_LIST_ALL)) do
            local at = unit:GetLocation()
            sum = (sum + unit:GetHealth() + at.x + at.y) % 8191
        end
        for slot = 0, 5 do
            local ability = bot:GetAbilityInSlot(slot)
            if ability ~= nil then sum = (sum * 2 + ability:GetLevel()) % 8191 end
            local item = bot:GetItemInSlot(slot)
            if item ~= nil then sum = (sum * 2 + item:GetCurrentCharges()) % 8191 end
        end
    end
    bot:Action_MoveToLocation(Vector(sum, 0, 0))
end
"#;

/// A plain laning bot: it learns what it can, fights the weakest enemy in reach, and otherwise follows its lane as far
/// as its team sees.
const LANING: &str = r#"
local lanes = {LANE_TOP, LANE_TOP, LANE_MID, LANE_BOT, LANE_BOT}
local function Weakest(units)
    local weakest
    for _, unit in ipairs(units) do
        if unit:IsAlive() and (weakest == nil or unit:GetHealth() < weakest:GetHealth()) then weakest = unit end
    end
    return weakest
end
function Think()
    local bot = GetBot()
    if not bot:IsAlive() then return end
    for slot = 0, 5 do
        local ability = bot:GetAbilityInSlot(slot)
        if ability ~= nil and bot:GetAbilityPoints() > 0 and ability:CanAbilityBeUpgraded() then
            bot:ActionImmediate_LevelAbility(ability:GetName())
            break
        end
    end
    local target = Weakest(bot:GetNearbyHeroes(900, true, BOT_MODE_NONE)) or Weakest(bot:GetNearbyLaneCreeps(1200, true))
    if target ~= nil then
        bot:Action_AttackUnit(target, false)
        return
    end
    local lane = lanes[1 + bot:GetPlayerID() % 5]
    local goal = GetLaneFrontLocation(GetTeam(), lane, -300)
    for ahead = -200, 400, 200 do
        local front = GetLaneFrontLocation(GetTeam(), lane, ahead)
        if IsLocationVisible(front) then goal = front end
    end
    bot:Action_MoveToLocation(goal)
end
"#;

/// A match on the full map with every hero in its lane.
#[derive(Clone)]
struct Stage {
    local: LocalMatch,
    sessions: Vec<BotSession>,
}

impl Stage {
    fn build() -> Self {
        let (mut local, opening) =
            support::opening_heroes_with_cheats(&HEROES, Vec::new(), DOTA_ID);
        let mut sessions = support::sessions(opening, &HEROES.map(|(_, hero)| hero));
        support::apply_cheats(&mut local, &mut sessions, 0, &[Cheat::StartGame]);
        for seat in 0..HEROES.len() {
            let equipment = [
                Cheat::Levels { count: 5 },
                Cheat::Item {
                    item: ItemId::TANGO,
                },
                Cheat::Item {
                    item: ItemId::IRON_BRANCH,
                },
                Cheat::Teleport {
                    at: lane_spot(&sessions[seat], seat),
                },
            ];
            support::apply_cheats(&mut local, &mut sessions, seat, &equipment);
        }
        support::advance_sessions(&mut local, &mut sessions, OPENING_TICKS);
        Self { local, sessions }
    }

    fn play(&mut self, teams: &mut [LuaTeam], mut sent: impl FnMut(&[u8])) {
        for orders in support::play_tick(&mut self.local, &mut self.sessions, teams) {
            for order in orders {
                sent(&encode_frame_to_vec(&order.message()).expect("an order fits a frame"));
            }
        }
    }
}

/// Beside the outer tower of the seat's lane.
fn lane_spot(session: &BotSession, seat: usize) -> Vec2 {
    let towers = match session.team() {
        Team::Radiant => session.map().radiant_towers,
        _ => session.map().dire_towers,
    };
    let lane = LANES[seat % SEATS];
    let tower = towers
        .iter()
        .find(|&&(at, tier, _)| at == lane && tier == 1);
    let side = 150 - 300 * (seat % 2) as i32;
    tower.expect("a tower").2 + Vec2::from_ints(side, 200)
}

/// The team's interpreter with one script for all its bots, loaded as a pack is.
fn team(side: Team, script: &str) -> LuaTeam {
    let seats: Vec<_> = HEROES
        .iter()
        .zip(0..)
        .filter(|((team, _), _)| *team == side)
        .map(|(&(_, hero), slot)| BotSeat {
            slot: SlotId::new(slot).expect("a slot"),
            hero,
        })
        .collect();
    let mut pack = ModuleBank::new(SCRIPT_LIMITS);
    pack.prepare_workshop();
    pack.insert("bot_generic", script.as_bytes())
        .expect("a script");
    let mut lua = LuaTeam::new(side, &seats, SCRIPT_LIMITS, support::DEFAULT_KEYS).expect("a team");
    lua.set_modules(pack).expect("a pack");
    lua.load_pack().expect("a pack");
    lua
}

fn laning_teams() -> [LuaTeam; 2] {
    [Team::Radiant, Team::Dire].map(|side| team(side, LANING))
}

/// FNV-1a.
struct Digest(u64);

impl Digest {
    const fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    fn take(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
    }
}

/// What the Radiant saw in each of the first turns of the match window.
fn record_turns(mut stage: Stage) -> Vec<BotSession> {
    let mut teams = laning_teams();
    (0..TURNS)
        .map(|_| {
            stage.play(&mut teams, |_| {});
            stage.sessions[0].clone()
        })
        .collect()
}

/// Runs the script over the turns, and digests where it sent its bots: that is how it reports what it read.
fn reported(script: &str, turns: &[BotSession]) -> u64 {
    let mut lua = team(Team::Radiant, script);
    let mut digest = Digest::new();
    for session in turns {
        let turn = lua.think(session).expect("a turn");
        support::assert_ran_clean(&turn);
        for order in turn.bots.iter().flat_map(|bot| &bot.orders) {
            let Some(Order::Move {
                target: NavTarget::Pos(at),
            }) = order.unit_order()
            else {
                panic!("a report is a move: {order:?}");
            };
            digest.take(&at.x.raw.to_le_bytes());
            digest.take(&at.y.raw.to_le_bytes());
        }
    }
    digest.0
}

/// Measures the turns of one team whose bots all run `script`.
fn bench_turns(c: &mut Criterion, name: &str, turns: &[BotSession], script: &str, pinned: u64) {
    let digest = reported(script, turns);
    assert_eq!(
        digest, pinned,
        "{name} reported something else: {digest:#018x}"
    );
    let mut group = c.benchmark_group("lua_host");
    group.sample_size(20);
    group.throughput(Throughput::Elements(turns.len() as u64));
    group.bench_function(name, |b| {
        b.iter_batched(
            || team(Team::Radiant, script),
            |mut lua| {
                for session in turns {
                    black_box(lua.think(session).expect("a turn"));
                }
                lua
            },
            BatchSize::PerIteration,
        );
    });
    group.finish();
}

fn queries(c: &mut Criterion) {
    let turns = record_turns(Stage::build());
    let asking = |cells: usize, script: &str| format!("local CELLS = {cells}\n{script}");
    let sparse = asking(SPARSE_CELLS, SPARSE);
    let name = format!("is_location_visible_sparse/{SPARSE_CELLS}");
    bench_turns(c, &name, &turns, &sparse, SPARSE_DIGEST);
    for (cells, pinned) in SWEPT_CELLS.into_iter().zip(SWEEP_DIGESTS) {
        let name = format!("is_location_visible_sweep/{cells}");
        let sweep = asking(cells, SWEEP);
        bench_turns(c, &name, &turns[..SWEEP_TURNS], &sweep, pinned);
    }
    bench_turns(c, "handle_lookups", &turns, HANDLES, HANDLES_DIGEST);
}

/// Measures the whole tick of a match of bots: both teams think, the world advances and every seat is told.
fn bot_match(c: &mut Criterion) {
    let stage = Stage::build();
    check_match(stage.clone());
    let mut group = c.benchmark_group("lua_host");
    group.sample_size(20);
    group.throughput(Throughput::Elements(u64::from(MATCH_TICKS)));
    group.bench_function(format!("bot_match_window/{MATCH_TICKS}"), |b| {
        b.iter_batched(
            || (stage.clone(), laning_teams()),
            |(mut stage, mut teams)| {
                for _ in 0..MATCH_TICKS {
                    support::play_tick(&mut stage.local, &mut stage.sessions, &mut teams);
                }
                (stage, teams)
            },
            BatchSize::PerIteration,
        );
    });
    group.finish();
}

fn check_match(mut stage: Stage) {
    let mut teams = laning_teams();
    let mut orders = Digest::new();
    for _ in 0..MATCH_TICKS {
        stage.play(&mut teams, |order| orders.take(order));
    }
    assert_eq!(stage.local.victor(), None, "the match must last the window");
    let digest = (stage.local.hash(), orders.0);
    assert_eq!(digest, MATCH_DIGEST, "the match moved: {digest:#018x?}");
}

criterion_group!(benches, queries, bot_match);
criterion_main!(benches);
